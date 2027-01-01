//! The app-owned catalog. Only folders selected through the picker enter this database.
mod covers;
mod index;
mod listening;
mod loudness;
mod materials;
mod playlists;
mod query;
mod storage;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tauri::State;
use tonearm_engine::{StreamOpener, StreamReader};

use crate::{AppState, blocking};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Reply<T> = std::result::Result<T, String>;

pub(crate) struct Library {
    pub(crate) directory: std::path::PathBuf,
    db: Mutex<Connection>,
    async_pool: tokio::sync::OnceCell<sqlx::SqlitePool>,
    thumbnail_work: Mutex<()>,
    catalog_revision: AtomicU64,
    meter: loudness::Worker,
    scans: Mutex<BTreeMap<i64, u64>>,
    errors: Mutex<BTreeMap<i64, String>>,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Library {
    /// The async pool for playlists and listening data, opened on first use.
    pub(super) async fn async_pool(&self) -> Result<&sqlx::SqlitePool> {
        // Both readers see the same WAL database. The scanner can publish batches while
        // a playlist is open; its SQLite transaction also performs any relinking.
        Ok(self
            .async_pool
            .get_or_try_init(|| async {
                SqlitePoolOptions::new()
                    .max_connections(2)
                    .connect_with(
                        SqliteConnectOptions::new()
                            .filename(self.directory.join("library.sqlite3"))
                            .foreign_keys(true)
                            .busy_timeout(Duration::from_secs(10)),
                    )
                    .await
            })
            .await?)
    }

    fn migrate(db: &mut Connection) -> Result<bool> {
        let migration = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i64 = migration.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 | 1 => {
                if version == 1 {
                    migration.execute_batch(
                        "DROP VIEW IF EXISTS track_rows;
                         DROP VIEW IF EXISTS album_rows;
                         DROP VIEW IF EXISTS artist_rows;",
                    )?;
                }
                migration.execute_batch(include_str!("schema.sql"))?;
                if version == 1 {
                    migration.execute_batch(
                        "INSERT OR IGNORE INTO dirty_dirs(root,dir) SELECT DISTINCT root,dir FROM files;",
                    )?;
                }
            }
            2..=15 => {}
            _ => return Err("This device library needs a newer version of Tonearm.".into()),
        }
        if version < 3 {
            migration.execute_batch(include_str!("scan_cache.sql"))?;
        }
        if version < 4 {
            migration.execute_batch(include_str!("playlists.sql"))?;
        }
        if version < 5 {
            migration.execute_batch(tonearm_listening::SCHEMA)?;
            migration.execute_batch(include_str!("listening.sql"))?;
        }
        if version < 6 {
            migration.execute_batch(
                "CREATE TABLE IF NOT EXISTS ambient_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id BETWEEN 1 AND 2251799813685247),
                preset TEXT NOT NULL UNIQUE
            ) STRICT;",
            )?;
        }
        if (2..7).contains(&version) {
            migration.execute_batch(
                "INSERT OR IGNORE INTO dirty_dirs(root,dir) SELECT DISTINCT root,dir FROM files;",
            )?;
        }
        if version < 8 {
            migration.execute_batch(include_str!("loudness.sql"))?;
            migration.execute_batch("DROP VIEW IF EXISTS track_rows;")?;
            migration.execute_batch(include_str!("schema.sql"))?;
        }
        if version < 9 {
            migration.execute_batch(tonearm_listening::radio::SCHEMA)?;
        }
        if version < 10 {
            // Reuse the generation invalidated on file replacement, CUE edits
            // and deletion even when loudness measurement is switched off.
            migration.execute_batch(
                "CREATE TABLE IF NOT EXISTS device_fades (
                    generation INTEGER PRIMARY KEY REFERENCES device_levels(generation) ON DELETE CASCADE,
                    result TEXT NOT NULL
                ) STRICT;",
            )?;
            migration.pragma_update(None, "user_version", 10)?;
        }
        if version < 11 {
            migration.execute_batch(tonearm_listening::discovery::SCHEMA)?;
            migration.execute_batch(include_str!("discovery.sql"))?;
            migration.pragma_update(None, "user_version", 11)?;
        }
        if version < 12 {
            migration.execute_batch(include_str!("materials.sql"))?;
            migration.pragma_update(None, "user_version", 12)?;
        }
        let discovery = migration.query_row(
            "SELECT enabled FROM discovery_settings WHERE id=1",
            [],
            |row| row.get(0),
        )?;
        // The shared mix/radio queries use this view. Only server folders can opt out.
        migration.execute_batch(
            "CREATE VIEW IF NOT EXISTS discovery_exclusions AS SELECT NULL AS id WHERE 0;
             CREATE VIEW IF NOT EXISTS discovery_tracks AS SELECT * FROM listening_tracks;",
        )?;
        if version < 13 {
            migration.execute_batch(include_str!("personal.sql"))?;
            migration.execute_batch(tonearm_listening::personal::SCHEMA)?;
            migration.pragma_update(None, "user_version", 13)?;
        }
        if version < 14 {
            migration.execute_batch(tonearm_listening::discovery::ORIGINS)?;
            migration.pragma_update(None, "user_version", 14)?;
        }
        if version < 15 {
            migration.execute_batch("DROP TRIGGER IF EXISTS levels_changed;")?;
            migration.execute_batch(include_str!("levels_changed.sql"))?;
            migration.pragma_update(None, "user_version", 15)?;
        }
        migration.commit()?;
        Ok(discovery)
    }

    pub fn open(dir: &Path, changed: impl Fn() + Send + Sync + 'static) -> Result<Arc<Self>> {
        std::fs::create_dir_all(dir)?;
        let mut db = Connection::open(dir.join("library.sqlite3"))?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")?;
        let discovery = Self::migrate(&mut db)?;
        Ok(Arc::new(Self {
            directory: dir.to_owned(),
            db: Mutex::new(db),
            async_pool: tokio::sync::OnceCell::new(),
            thumbnail_work: Mutex::default(),
            catalog_revision: AtomicU64::default(),
            meter: loudness::Worker::new(discovery),
            scans: Mutex::default(),
            errors: Mutex::default(),
            changed: Box::new(changed),
        }))
    }
    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self) -> Result<Value> {
        let db = self.db();
        let scans = self.scans.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stmt = db.prepare(
            "SELECT r.id,r.name,r.location,r.scanned_at,
                    (SELECT count(*) FROM files f JOIN tracks t ON t.file=f.id WHERE f.root=r.id),
                    (SELECT count(*) FROM file_issues i JOIN files f ON f.id=i.file WHERE f.root=r.id)
             FROM roots r ORDER BY r.name COLLATE NOCASE,r.id",
        )?;
        let mut examples = db.prepare(
            "SELECT f.rel,i.message FROM file_issues i JOIN files f ON f.id=i.file
             WHERE f.root=? ORDER BY f.rel LIMIT 5",
        )?;
        let folders = stmt.query_map([], |r| {
            let id: i64 = r.get(0)?;
            let issue_count: i64 = r.get(5)?;
            let mut issues = Vec::new();
            if issue_count > 0 {
                issues = examples.query_map([id], |row| {
                    Ok(json!({"path": row.get::<_, String>(0)?, "message": row.get::<_, String>(1)?}))
                })?.collect::<rusqlite::Result<_>>()?;
            }
            Ok(json!({
                "id": -id, "name": r.get::<_,String>(1)?, "location": r.get::<_,String>(2)?,
                "scannedAt": r.get::<_,Option<i64>>(3)?, "scanning": scans.contains_key(&id),
                "trackCount": r.get::<_,i64>(4)?, "issueCount": issue_count, "issues": issues
            }))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        let loudness = self.meter.status(&db)?;
        let discovery = self.meter.profile_status(&db)?;
        let scan = (!scans.is_empty()).then(|| json!({"found":scans.values().sum::<u64>()}));
        let errors = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(
            json!({"folders":folders,"scan":scan,"discovery":discovery,"loudness":loudness,"error":errors.values().next(),
            "catalogRevision":self.catalog_revision.load(Ordering::Relaxed)}),
        )
    }

    fn add(&self, folder: &storage::Folder) -> Result<i64> {
        let db = self.db();
        #[cfg(not(target_os = "android"))]
        {
            let mut stmt = db.prepare("SELECT locator FROM roots WHERE locator != ?")?;
            for other in stmt.query_map([&folder.locator], |r| r.get::<_, String>(0))? {
                let other = other?;
                let chosen = Path::new(&folder.locator);
                if chosen.starts_with(&other) || Path::new(&other).starts_with(chosen) {
                    return Err("Part of this folder is already in your device library.".into());
                }
            }
        }
        let id = db.query_row(
            "INSERT INTO roots(locator,name,location) VALUES(?,?,?)
             ON CONFLICT(locator) DO UPDATE SET name=excluded.name,location=excluded.location RETURNING id",
            params![folder.locator,folder.name,folder.location], |r| r.get(0),
        )?;
        self.catalog_revision.fetch_add(1, Ordering::Relaxed);
        Ok(id)
    }

    fn remove(&self, id: i64) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let locator: String = tx.query_row(
            "DELETE FROM roots WHERE id=? RETURNING locator",
            [id],
            |r| r.get(0),
        )?;
        index::clean(&tx)?;
        tx.commit()?;
        self.catalog_revision.fetch_add(1, Ordering::Relaxed);
        self.errors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        self.scans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        #[cfg(target_os = "android")]
        let release = crate::android::release_folder(&locator);
        #[cfg(not(target_os = "android"))]
        drop(locator);
        drop(db);
        (self.changed)();
        #[cfg(target_os = "android")]
        release?;
        Ok(())
    }

    fn start(self: &Arc<Self>, id: i64) -> Result<()> {
        let (locator, name): (String, String) =
            self.db()
                .query_row("SELECT locator,name FROM roots WHERE id=?", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        {
            let mut scans = self.scans.lock().unwrap_or_else(PoisonError::into_inner);
            if scans.contains_key(&id) {
                return Ok(());
            }
            scans.insert(id, 0);
        }
        self.errors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        (self.changed)();
        let library = Arc::clone(self);
        tauri::async_runtime::spawn_blocking(move || library.run_scan(id, &locator, &name));
        Ok(())
    }

    fn run_scan(self: &Arc<Self>, id: i64, locator: &str, name: &str) {
        let result = self.scan(id, locator);
        let mut scans = self.scans.lock().unwrap_or_else(PoisonError::into_inner);
        if scans.remove(&id).is_some()
            && let Err(e) = result
        {
            self.errors
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(id, format!("Couldn't finish scanning {name}: {e}"));
        }
        drop(scans);
        self.resume_measurement();
        (self.changed)();
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(crate) fn rescan_saved(self: &Arc<Self>) -> Result<()> {
        let ids = self
            .db()
            .prepare("SELECT id FROM roots")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        for id in ids {
            self.start(id)?;
        }
        Ok(())
    }

    #[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
    pub(crate) fn index_fixture(&self, path: &Path) -> i64 {
        let folder = storage::desktop_folder(path).unwrap();
        let id = self.add(&folder).unwrap();
        self.scans.lock().unwrap().insert(id, 0);
        let result = self.scan(id, &folder.locator);
        self.scans.lock().unwrap().remove(&id);
        result.unwrap();
        -id
    }

    pub(crate) fn open_file(&self, id: i64) -> Result<File> {
        let (root,locator):(String,String) = self.db().query_row("SELECT r.locator,f.locator FROM tracks t JOIN files f ON f.id=t.file JOIN roots r ON r.id=f.root WHERE t.id=?",
            [key(id)?],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or("This track is no longer in the device library.")?;
        Ok(storage::open(&root, &locator, &self.directory)?)
    }

    pub(crate) fn track(self: &Arc<Self>, id: i64, name: &str) -> Arc<dyn StreamOpener> {
        Arc::new(DeviceTrack {
            library: self.clone(),
            id,
            extension: Path::new(name)
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase),
        })
    }

    pub(crate) fn cached_fade(
        &self,
        id: i64,
        start_ms: u64,
        end_ms: Option<u64>,
    ) -> Option<(i64, Option<tonearm_core::smart_fade::Analysis>)> {
        let start = i64::try_from(start_ms).ok()?;
        let end = end_ms.map(i64::try_from).transpose().ok()?;
        let (generation, cached): (i64, Option<String>) = self
            .db()
            .query_row(
                "SELECT x.generation,f.result FROM device_levels x JOIN tracks t ON t.id=x.track_id
             LEFT JOIN device_fades f ON f.generation=x.generation
             WHERE t.id=? AND t.start=? AND (t.metadata->>'$.endMs') IS ?",
                params![key(id).ok()?, start, end],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()?;
        Some((
            generation,
            cached.and_then(|s| serde_json::from_str(&s).ok()),
        ))
    }
}
fn key(id: i64) -> Result<i64> {
    id.checked_neg()
        .filter(|n| *n > 0)
        .ok_or_else(|| "Expected a device library ID.".into())
}

struct DeviceTrack {
    library: Arc<Library>,
    id: i64,
    extension: Option<String>,
}
impl StreamOpener for DeviceTrack {
    fn smart_fade_analysis(
        &self,
        start_ms: u64,
        end_ms: Option<u64>,
        active: &dyn Fn() -> bool,
    ) -> Option<tonearm_core::smart_fade::Analysis> {
        if !active() {
            return None;
        }
        let (generation, cached) = self.library.cached_fade(self.id, start_ms, end_ms)?;
        if let Some(result) = cached {
            return Some(result);
        }

        // Never hold the scanner's connection while opening a document URI
        // or reading the file. A rescan during analysis invalidates this write.
        let mut decoder =
            tonearm_engine::Decoder::open_stream(self.open().ok()?, self.extension.as_deref())
                .ok()?;
        let result =
            tonearm_engine::decode::smart_fade::analyse(&mut decoder, start_ms, end_ms, active)?;
        let json = serde_json::to_string(&result).ok()?;
        let saved = self
            .library
            .db()
            .execute(
                "INSERT OR REPLACE INTO device_fades(generation,result)
             SELECT generation,? FROM device_levels WHERE generation=?",
                params![json, generation],
            )
            .ok()?;
        (saved == 1).then_some(result)
    }

    fn cached_loudness(&self) -> Option<tonearm_core::loudness::Loudness> {
        self.library
            .db()
            .query_row(
                "SELECT x.lufs,x.peak_db,a.lufs,a.peak_db FROM tracks t
             JOIN device_levels x ON x.track_id=t.id
             LEFT JOIN device_album_levels a ON a.album_id=t.album WHERE t.id=?",
                [key(self.id).ok()?],
                |r| {
                    Ok(tonearm_core::loudness::Loudness {
                        track_lufs: r.get(0)?,
                        track_peak_db: r.get(1)?,
                        album_lufs: r.get(2)?,
                        album_peak_db: r.get(3)?,
                    })
                },
            )
            .ok()
    }

    fn open(&self) -> tonearm_core::Result<Box<dyn StreamReader>> {
        let f = self
            .library
            .open_file(self.id)
            .map_err(|e| tonearm_core::Error::Decode(e.to_string()))?;
        Ok(Box::new(crate::server::LocalFile::new(f)?))
    }
    fn extension(&self) -> Option<String> {
        self.extension.clone()
    }
    fn local_original(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        "Local file".into()
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Action {
    AddFolder,
    Discovery { enabled: bool },
    RemoveFolder { id: i64 },
    Rescan { id: i64 },
}

#[tauri::command]
pub(super) async fn local_state(app: tauri::AppHandle) -> Reply<Value> {
    blocking(app, |s| s.device.state().map_err(|e| e.to_string())).await
}
#[tauri::command]
pub(super) async fn local_action(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    action: Action,
) -> Reply<()> {
    let lib = state.device.clone();
    match action {
        Action::Discovery { enabled } => {
            blocking(app, move |_| {
                lib.set_discovery(enabled).map_err(|e| e.to_string())
            })
            .await
        }
        Action::AddFolder => {
            if let Some(folder) = storage::pick(app).await.map_err(|e| e.to_string())? {
                tauri::async_runtime::spawn_blocking(move || {
                    lib.add(&folder).and_then(|id| lib.start(id))
                })
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        Action::RemoveFolder { id } => {
            tauri::async_runtime::spawn_blocking(move || lib.remove(key(id)?))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())
        }
        Action::Rescan { id } => key(id)
            .and_then(|id| lib.start(id))
            .map_err(|e| e.to_string()),
    }
}
#[tauri::command]
pub(super) async fn local_get(app: tauri::AppHandle, path: String) -> Reply<Value> {
    if path == "playlists"
        || path.starts_with("playlists/")
        || tonearm_listening::is_listening_path(&path)
    {
        return local_send(app, "GET".into(), path, None).await;
    }
    blocking(app, move |s| s.device.get(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub(super) async fn local_send(
    app: tauri::AppHandle,
    method: String,
    path: String,
    body: Option<Value>,
) -> Reply<Value> {
    use tauri::Manager;
    let lib = app.state::<AppState>().device.clone();
    let reply = if tonearm_listening::is_listening_path(&path) {
        lib.listening_request(&method, &path, body).await
    } else {
        lib.playlist_request(&method, &path, body).await
    };
    reply.map_err(|e| e.to_string())
}

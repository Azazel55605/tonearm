//! Self-contained snapshots for an operator-selected directory. Never place
//! the unsanitised database or a partial snapshot on the network share.
use crate::{
    artwork_store::ArtworkStore,
    config::{CONFIG_FILE, Config, Paths},
    db::now,
    scanner::changes::digest,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, SqlitePool, sqlite::SqliteConnectOptions};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    fs,
    sync::{Mutex, OwnedMutexGuard},
};

mod restore;
pub use restore::command;

const LIGHTS: &str = "lighting.json";
const SIGN_INS: &[&str] = &[
    "Sign in again on each client",
    "Recreate API tokens",
    "Reconnect provider accounts and AcoustID",
    "Pair Sendspin players and kiosks again",
];
const CONTENTS: &[&str] = &[
    "Catalog and audio analysis",
    "Original library artwork",
    "Accounts (including password hashes), playlists, history, favourites, radio and listening scenes",
    "Receiver, server and lighting settings",
    "Metadata and folder overrides, edition groups",
];
const EXCLUDED: &[&str] = &[
    "Music and sidecars",
    "Device downloads",
    "Environment variables and provider keys",
    "Podcast subscriptions, integration credentials and pending listens",
    "Sessions, API tokens, Sendspin keys, reader and Home Assistant pairings",
    "Generated thumbnails and video",
];

pub(crate) struct Backups {
    paths: Paths,
    directory: PathBuf,
    db: SqlitePool,
    lock: Arc<Mutex<()>>,
    scanner: std::sync::Weak<crate::scanner::Scanner>,
}

#[derive(sqlx::FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Schedule {
    enabled: bool,
    interval_hours: i64,
    retain: i64,
    last_attempt: Option<i64>,
    last_success: Option<i64>,
    last_error: Option<String>,
}
impl Schedule {
    fn next(&self) -> Option<i64> {
        self.enabled.then(|| {
            self.last_attempt.map_or(0, |t| {
                t + if self.last_error.is_some() {
                    3600
                } else {
                    self.interval_hours * 3600
                }
            })
        })
    }
}

fn directory(paths: &Paths) -> PathBuf {
    std::env::var_os("TONEARM_BACKUP_DIR")
        .filter(|p| !p.is_empty())
        .map_or_else(|| paths.config_dir.join("backups"), PathBuf::from)
}

impl Backups {
    pub(crate) fn start(
        db: &SqlitePool,
        paths: &Paths,
        scanner: &Arc<crate::scanner::Scanner>,
    ) -> Arc<Self> {
        let this = Arc::new(Self {
            paths: paths.clone(),
            scanner: Arc::downgrade(scanner),
            directory: directory(paths),
            db: db.clone(),
            lock: Arc::default(),
        });
        let weak = Arc::downgrade(&this);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let Some(me) = weak.upgrade() else { break };
                if me.db.is_closed() {
                    break;
                }
                if let Ok(schedule) = me.schedule().await
                    && schedule.next().is_some_and(|n| n <= now())
                    && let Some(scanner) = me.scanner.upgrade()
                    && scanner.running().await.is_none()
                {
                    me.request();
                }
            }
        });
        this
    }
    async fn schedule(&self) -> Result<Schedule> {
        Ok(sqlx::query_as("SELECT * FROM backup_schedule WHERE id=1")
            .fetch_one(&self.db)
            .await?)
    }
    pub(crate) async fn status(&self) -> Result<Value> {
        // The worker clears its interruption marker before releasing the lock.
        // If it finishes during the query, keep showing progress for this poll
        // instead of pairing an in-progress schedule with an idle worker.
        let started_busy = self.lock.try_lock().is_err();
        let mut schedule = self.schedule().await?;
        let running = started_busy || self.lock.try_lock().is_err();
        if running
            && schedule.last_error.as_deref() == Some("Snapshot interrupted before completion.")
        {
            schedule.last_error = None;
        }
        let (files, error) = match snapshots(&self.directory).await {
            Ok(files) => (files, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        Ok(
            json!({"directory":self.directory,"schedule":schedule,"nextAt":schedule.next(),
            "running":running,"snapshots":files,"directoryError":error,
            "includes":CONTENTS,"excludes":EXCLUDED,"reentry":SIGN_INS}),
        )
    }
    pub(crate) fn request(self: &Arc<Self>) -> bool {
        let Ok(guard) = self.lock.clone().try_lock_owned() else {
            return false;
        };
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(e) = this.run(guard).await {
                tracing::error!(error=%e,"backup failed");
            }
        });
        true
    }
    async fn run(&self, _guard: OwnedMutexGuard<()>) -> Result<()> {
        sqlx::query("UPDATE backup_schedule SET last_attempt=unixepoch(),last_error='Snapshot interrupted before completion.'").execute(&self.db).await?;
        match self.create().await {
            Ok(()) => {
                sqlx::query("UPDATE backup_schedule SET last_success=unixepoch(),last_error=NULL")
                    .execute(&self.db)
                    .await?;
            }
            Err(e) => {
                sqlx::query("UPDATE backup_schedule SET last_error=?")
                    .bind(format!("{e:#}"))
                    .execute(&self.db)
                    .await?;
                return Err(e);
            }
        }
        Ok(())
    }
    async fn create(&self) -> Result<()> {
        let roots: Vec<String> = sqlx::query_scalar("SELECT path FROM library_roots")
            .fetch_all(&self.db)
            .await?;
        if self.directory == self.paths.config_dir.join("backups") {
            let base = fs::canonicalize(&self.paths.config_dir).await?;
            ensure!(
                !roots.iter().any(|r| base.starts_with(r)),
                "Use a config directory outside the music library"
            );
            fs::create_dir_all(&self.directory).await?;
        }
        // Never create a missing, operator-provided network mount.
        ensure!(
            fs::metadata(&self.directory)
                .await
                .context("Check the backup mount")?
                .is_dir(),
            "Expected a backup directory"
        );
        let target = fs::canonicalize(&self.directory).await?;
        ensure!(
            !roots.iter().any(|r| target.starts_with(r)),
            "Use a backup directory outside the music library"
        );
        let scratch = tempfile::tempdir_in(&self.paths.config_dir)?;
        let raw = scratch.path().join("private.db");
        let clean = scratch.path().join("export.db");
        let scanner = self.scanner.upgrade().context("Server stopped")?;
        let guard = scanner.current.lock().await;
        ensure!(guard.is_none(), "Wait for the library scan to complete");
        sqlx::query("VACUUM INTO ?")
            .bind(as_text(&raw)?)
            .execute(&self.db)
            .await?;
        let mut db = connect(&raw, false).await?;
        let instance: String = sqlx::query_scalar("SELECT instance FROM download_revision")
            .fetch_one(&mut db)
            .await?;
        ensure!(hex(&instance, 32), "Invalid server identity");
        sqlx::raw_sql("DELETE FROM sessions; DELETE FROM api_tokens; DELETE FROM provider_accounts;
            DELETE FROM brainz_accounts; DELETE FROM discogs_account;
            DELETE FROM provider_tracks WHERE provider='podcasts'; DELETE FROM podcast_feeds;
            DELETE FROM provider_artwork WHERE provider='podcasts';
            DELETE FROM sendspin_players; DELETE FROM sendspin_identity; DELETE FROM automation_pairings;
            UPDATE acoustid_settings SET credentials=NULL, enabled=0;
            UPDATE backup_schedule SET enabled=0,last_attempt=NULL,last_success=NULL,last_error=NULL;
            UPDATE scan_jobs SET status='failed',finished_at=unixepoch(),message='Scan interrupted at snapshot.' WHERE status='running';
            CREATE TABLE backup_resources (name TEXT PRIMARY KEY NOT NULL, data BLOB NOT NULL) STRICT;")
            .execute(&mut db).await?;
        add_resources(&mut db, &self.paths).await?;
        drop(guard);
        // A second VACUUM strips deleted rows and unused pages.
        sqlx::query("VACUUM INTO ?")
            .bind(as_text(&clean)?)
            .execute(&mut db)
            .await?;
        db.close().await?;
        let mut check = connect(&clean, true).await?;
        validate(&mut check).await?;
        check.close().await?;
        let hash = file_hash(&clean).await?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        let name = format!("tonearm-{instance}-{stamp:013}-{hash}.sqlite");
        let dir = self.directory.clone();
        let published = name.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            let mut out = tempfile::NamedTempFile::new_in(&dir)?;
            std::io::copy(&mut std::fs::File::open(clean)?, out.as_file_mut())?;
            out.as_file().sync_all()?;
            ensure!(
                digest(out.path())? == hash,
                "Snapshot verification failed on destination"
            );
            out.persist_noclobber(dir.join(published))?;
            Ok(())
        })
        .await??;
        let keep = usize::try_from(self.schedule().await?.retain)?.max(1);
        for old in snapshots(&self.directory)
            .await?
            .into_iter()
            .filter(|f| f.instance == instance)
            .skip(keep)
        {
            if old.id != name {
                fs::remove_file(self.directory.join(old.id)).await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn preview(&self, id: &str) -> Result<Value> {
        let stage = tempfile::tempdir_in(&self.paths.config_dir)?;
        let (_, preview) = stage_and_preview(&self.directory, id, stage.path()).await?;
        Ok(preview)
    }
}

fn as_text(path: &Path) -> Result<&str> {
    path.to_str().context("Unsupported path encoding")
}
fn hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| b.is_ascii_hexdigit())
}
async fn file_hash(path: &Path) -> Result<String> {
    let p = path.to_owned();
    Ok(tokio::task::spawn_blocking(move || digest(&p)).await??)
}

async fn connect(path: &Path, read_only: bool) -> Result<SqliteConnection> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(read_only)
        .foreign_keys(true);
    Ok(SqliteConnection::connect_with(&options).await?)
}

async fn add_resources(db: &mut SqliteConnection, paths: &Paths) -> Result<()> {
    let config = match fs::read_to_string(paths.config_dir.join(CONFIG_FILE)).await {
        Ok(text) => toml::from_str::<Config>(&text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(e) => return Err(e.into()),
    };
    let lights = match fs::read(paths.config_dir.join(LIGHTS)).await {
        Ok(data) => serde_json::from_slice::<Vec<tonearm_lights::Light>>(&data)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    let hashes: Vec<String> = sqlx::query_scalar("SELECT hash FROM artwork")
        .fetch_all(&mut *db)
        .await?;
    let mut tx = db.begin().await?;
    sqlx::query("INSERT INTO backup_resources VALUES (?,?),(?,?)")
        .bind(CONFIG_FILE)
        .bind(toml::to_string(&config)?.into_bytes())
        .bind(LIGHTS)
        .bind(serde_json::to_vec(&lights)?)
        .execute(&mut *tx)
        .await?;
    for hash in hashes {
        ensure!(hex(&hash, 64), "Invalid cover identity");
        let data = fs::read(paths.cache_dir.join("artwork").join(&hash))
            .await
            .context("Missing original artwork. Rescan the library before backing up")?;
        ensure!(ArtworkStore::hash(&data) == hash, "Corrupt artwork {hash}");
        sqlx::query("INSERT INTO backup_resources VALUES (?,?)")
            .bind(hash)
            .bind(data)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    id: String,
    created_at: i64,
    bytes: u64,
    #[serde(skip)]
    instance: String,
}
fn parse(id: &str) -> Option<(&str, i64, &str)> {
    let name = id.strip_prefix("tonearm-")?.strip_suffix(".sqlite")?;
    let (instance, rest) = name.split_once('-')?;
    let (stamp, hash) = rest.split_once('-')?;
    if !hex(instance, 32)
        || !hex(hash, 64)
        || stamp.len() != 13
        || !stamp.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some((instance, stamp.parse::<i64>().ok()? / 1000, hash))
}
async fn snapshots(dir: &Path) -> Result<Vec<Snapshot>> {
    let mut files = Vec::new();
    let mut entries = match fs::read_dir(dir).await {
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::env::var_os("TONEARM_BACKUP_DIR").is_none() =>
        {
            return Ok(files);
        }
        result => result?,
    };
    while let Some(entry) = entries.next_entry().await? {
        let id = entry.file_name().to_string_lossy().into_owned();
        if let Some((instance, created_at, _)) = parse(&id)
            && entry.file_type().await?.is_file()
        {
            files.push(Snapshot {
                instance: instance.into(),
                created_at,
                bytes: entry.metadata().await?.len(),
                id,
            });
        }
    }
    files.sort_by(|a, b| b.id[41..].cmp(&a.id[41..]));
    Ok(files)
}

async fn validate(db: &mut SqliteConnection) -> Result<()> {
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut *db)
        .await?;
    ensure!(integrity == "ok", "Database integrity check failed");
    let broken: i64 = sqlx::query_scalar("SELECT count(*) FROM pragma_foreign_key_check")
        .fetch_one(&mut *db)
        .await?;
    ensure!(broken == 0, "Broken database references");
    let applied: Vec<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT version,checksum FROM _sqlx_migrations WHERE success=1 ORDER BY version",
    )
    .fetch_all(&mut *db)
    .await?;
    let expected = sqlx::migrate!("./migrations");
    ensure!(
        applied
            .iter()
            .map(|(v, h)| (*v, h.as_slice()))
            .eq(expected.iter().map(|m| (m.version, m.checksum.as_ref()))),
        "Restore with a matching Tonearm database version"
    );
    let invalid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sessions) OR EXISTS(SELECT 1 FROM api_tokens)
        OR EXISTS(SELECT 1 FROM automation_pairings) OR EXISTS(SELECT 1 FROM provider_accounts) OR EXISTS(SELECT 1 FROM sendspin_identity) OR EXISTS(SELECT 1 FROM sendspin_players)
        OR EXISTS(SELECT 1 FROM brainz_accounts) OR EXISTS(SELECT 1 FROM discogs_account)
        OR EXISTS(SELECT 1 FROM podcast_feeds)
        OR EXISTS(SELECT 1 FROM acoustid_settings WHERE credentials IS NOT NULL)
        OR EXISTS(SELECT 1 FROM artwork WHERE hash NOT IN (SELECT name FROM backup_resources))").fetch_one(&mut *db).await?;
    ensure!(!invalid, "Incomplete or unsanitised snapshot");
    Ok(())
}

async fn resource(db: &mut SqliteConnection, name: &str) -> Result<Vec<u8>> {
    Ok(
        sqlx::query_scalar("SELECT data FROM backup_resources WHERE name=?")
            .bind(name)
            .fetch_one(db)
            .await?,
    )
}

async fn stage_and_preview(directory: &Path, id: &str, stage: &Path) -> Result<(PathBuf, Value)> {
    let (instance, created_at, hash) = parse(id).context("Invalid snapshot name")?;
    let source = directory.join(id);
    ensure!(
        fs::symlink_metadata(&source).await?.is_file(),
        "Expected a regular snapshot file"
    );
    let staged = stage.join("staged.sqlite");
    fs::copy(source, &staged).await?;
    ensure!(
        file_hash(&staged).await? == hash,
        "Backup checksum mismatch"
    );
    let mut db = connect(&staged, true).await?;
    validate(&mut db).await?;
    let identity: String = sqlx::query_scalar("SELECT instance FROM download_revision")
        .fetch_one(&mut db)
        .await?;
    ensure!(instance == identity, "Snapshot identity mismatch");
    let counts:sqlx::types::Json<Value>=sqlx::query_scalar("SELECT json_object(
        'tracks',(SELECT count(*) FROM tracks),'albums',(SELECT count(*) FROM albums),'artwork',(SELECT count(*) FROM artwork),
        'users',(SELECT count(*) FROM users),'playlists',(SELECT count(*) FROM playlists),'plays',(SELECT count(*) FROM plays),
        'favourites',(SELECT count(*) FROM favourites),'stations',(SELECT count(*) FROM radio_stations),
        'overrides',(SELECT count(*) FROM folder_settings),'receivers',(SELECT count(*) FROM cast_devices))").fetch_one(&mut db).await?;
    let config: Config =
        toml::from_str(std::str::from_utf8(&resource(&mut db, CONFIG_FILE).await?)?)?;
    let _: Vec<tonearm_lights::Light> = serde_json::from_slice(&resource(&mut db, LIGHTS).await?)?;
    let roots: Vec<String> = sqlx::query_scalar("SELECT path FROM library_roots ORDER BY path")
        .fetch_all(&mut db)
        .await?;
    db.close().await?;
    let mut mounts = Vec::new();
    for path in roots {
        let available = fs::metadata(&path).await.is_ok_and(|m| m.is_dir());
        mounts.push(json!({"path":path,"available":available}));
    }
    Ok((
        staged,
        json!({"id":id,"createdAt":created_at,"sha256":hash,"counts":counts,"mounts":mounts,
        "port":config.server.port,"includes":CONTENTS,"excludes":EXCLUDED,"reentry":SIGN_INS,
        "replaces":["tonearm.db",CONFIG_FILE,LIGHTS],"scheduleDisabled":true}),
    ))
}

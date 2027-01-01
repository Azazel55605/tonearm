//! File identity is based on bytes. Never infer a move from tags or a file name.
use super::{
    ApiError, AtomicBool, FileKind, FoundFile, HashMap, HashSet, Ordering, Path, PathBuf, RootRow,
    SqlitePool, scan,
};
use sha2::{Digest, Sha256};

pub(crate) fn digest(path: &Path) -> std::io::Result<String> {
    use std::{fmt::Write, io::Read};
    let mut sha = Sha256::new();
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    let mut result = String::with_capacity(64);
    for byte in sha.finalize() {
        let _ = write!(result, "{byte:02x}");
    }
    Ok(result)
}

pub(super) fn walk(
    base: &Path,
    path: &Path,
    exclude: &[PathBuf],
) -> (
    Vec<FoundFile>,
    Vec<String>,
    Option<String>,
    HashSet<PathBuf>,
) {
    let Some(meta) = base.metadata().ok().filter(std::fs::Metadata::is_dir) else {
        return (
            vec![],
            vec![format!("Library folder unavailable: {}", base.display())],
            None,
            HashSet::new(),
        );
    };
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        Some(format!("{}:{}", meta.dev(), meta.ino()))
    };
    #[cfg(not(unix))]
    let identity = Some(format!("{:?}", meta.created()));
    if !path.starts_with(base)
        || path.canonicalize().ok().as_deref() != Some(path)
        || !path.is_dir()
        || exclude.iter().any(|e| path.starts_with(e))
    {
        return (
            vec![],
            vec![format!(
                "Folder unavailable or excluded: {}",
                path.display()
            )],
            identity,
            HashSet::new(),
        );
    }
    let (mut files, errors) = scan::walk_with(path, exclude, |p| {
        if p.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lrc"))
        {
            Some(FileKind::Lyrics)
        } else {
            FileKind::of(p)
        }
    });
    let mut lyrics = HashSet::new();
    files.retain(|f| {
        if f.kind == FileKind::Lyrics {
            lyrics.insert(f.path.with_extension(""));
            false
        } else {
            true
        }
    });
    (files, errors, identity, lyrics)
}

pub(super) async fn availability(
    db: &SqlitePool,
    root: &RootRow,
    whole: bool,
    identity: Option<String>,
    empty: bool,
    errors: &[String],
) -> Result<Option<String>, ApiError> {
    let mut issue = errors.first().cloned();
    if whole && empty && issue.is_none() {
        let changed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM files WHERE root_id=?) AND ? IS NOT (SELECT identity FROM root_status WHERE root_id=?)")
            .bind(root.id).bind(&identity).bind(root.id).fetch_one(db).await?;
        if changed {
            issue = Some(format!(
                "Empty library mount changed: {}. Check the mount and scan again.",
                root.path
            ));
        }
    }
    if whole || identity.is_none() {
        sqlx::query("INSERT INTO root_status(root_id,checked_at,identity,issue) VALUES(?,unixepoch(),?,?)
            ON CONFLICT(root_id) DO UPDATE SET checked_at=excluded.checked_at,issue=excluded.issue,
            identity=CASE WHEN excluded.issue IS NULL THEN excluded.identity ELSE root_status.identity END")
            .bind(root.id).bind(identity.filter(|_|issue.is_none())).bind(&issue).execute(db).await?;
    }
    Ok(issue)
}

pub(super) async fn facts(db: &SqlitePool, id: i64) -> Result<HashMap<String, bool>, ApiError> {
    let rows: Vec<(String,bool)>=sqlx::query_as("SELECT path,has_lrc FROM files JOIN file_facts ON file_id=files.id WHERE root_id=? AND (digest IS NOT NULL OR error IS NOT NULL)").bind(id).fetch_all(db).await?;
    Ok(rows.into_iter().collect())
}

/// Only read bytes for new, changed or previously unmeasured audio.
/// A changed CUE sheet or cover must not rehash all other files.
pub(super) fn inspect(paths: &[(PathBuf, bool)]) -> HashMap<PathBuf, (Option<String>, bool)> {
    paths
        .iter()
        .map(|(p, lyrics)| (p.clone(), (digest(p).ok(), *lyrics)))
        .collect()
}

pub(super) struct Plan {
    pub root_id: i64,
    pub found: Vec<FoundFile>,
    pub changes: scan::Changes,
    pub lyrics: HashSet<PathBuf>,
}

/// Hold both folders together while their CUE sheets and audio await review.
pub(super) async fn review(
    db: &SqlitePool,
    plans: &[Plan],
    whole: bool,
    cancel: &AtomicBool,
) -> Result<HashSet<PathBuf>, ApiError> {
    let removed: HashSet<&Path> = plans
        .iter()
        .flat_map(|plan| plan.changes.removed.iter().map(PathBuf::as_path))
        .collect();
    let mut by_size: HashMap<u64, HashMap<String, Vec<i64>>> = HashMap::new();
    if !removed.is_empty() {
        let old:Vec<(i64,String,i64,String)>=sqlx::query_as("SELECT f.id,path,size,digest FROM files f JOIN file_facts ON file_id=f.id WHERE digest IS NOT NULL AND size>0 AND EXISTS(SELECT 1 FROM tracks WHERE file_id=f.id)").fetch_all(db).await?;
        for (id, path, size, hash) in old {
            if removed.contains(Path::new(&path))
                && matches!(tokio::fs::try_exists(&path).await, Ok(false))
            {
                by_size
                    .entry(size.unsigned_abs())
                    .or_default()
                    .entry(hash)
                    .or_default()
                    .push(id);
            }
        }
    }
    let mut candidates = Vec::new();
    for Plan {
        root_id: root,
        changes,
        ..
    } in plans
    {
        for file in &changes.added {
            if cancel.load(Ordering::SeqCst) {
                return Ok(HashSet::new());
            }
            if file.kind != FileKind::Audio {
                continue;
            }
            let Some(hashes) = by_size.get(&file.size) else {
                continue;
            };
            let path = file.path.clone();
            let hash = tokio::task::spawn_blocking(move || digest(&path))
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))??;
            if let Some(ids) = hashes.get(&hash) {
                for &id in ids {
                    candidates.push((
                        id,
                        *root,
                        file.path.to_string_lossy().into_owned(),
                        hash.clone(),
                    ));
                }
            }
        }
    }
    // Do not take a WAL snapshot until the writer is available. Hashing and
    // file inspection above never hold the write lock.
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if whole {
        sqlx::query("DELETE FROM move_candidates WHERE dismissed=0 AND root_id IN(SELECT root_id FROM root_status WHERE issue IS NULL) AND file_id IN (SELECT id FROM files WHERE root_id IN (SELECT root_id FROM root_status WHERE issue IS NULL))").execute(&mut *tx).await?;
    }
    for (id, root, path, hash) in candidates {
        sqlx::query(
            "INSERT OR IGNORE INTO move_candidates(file_id,root_id,path,digest) VALUES(?,?,?,?)",
        )
        .bind(id)
        .bind(root)
        .bind(path)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    }
    let pending:Vec<(String,String)>=sqlx::query_as("SELECT f.path,m.path FROM move_candidates m JOIN files f ON f.id=m.file_id WHERE dismissed=0").fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(pending
        .into_iter()
        .flat_map(|(a, b)| [a, b])
        .filter_map(|p| Path::new(&p).parent().map(Path::to_owned))
        .collect())
}
/// Populate search from sidecars without hashing the audio again on upgrade
/// or when only an LRC changed. The scanner already tracks additions/removals.
pub(super) async fn index_lyrics(
    db: &SqlitePool,
    root: i64,
    cancel: &AtomicBool,
) -> Result<(), ApiError> {
    let rows:Vec<(i64,String,Option<String>)>=sqlx::query_as(
        "SELECT f.id,f.path,x.lrc_stamp FROM files f JOIN file_facts x ON x.file_id=f.id WHERE f.root_id=? AND x.has_lrc=1"
    ).bind(root).fetch_all(db).await?;
    for chunk in rows.chunks(128) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let files = chunk.to_vec();
        let updates = tokio::task::spawn_blocking(move || {
            files
                .into_iter()
                .filter_map(|(id, path, old)| {
                    let (stamp, text) = sidecar(Path::new(&path), old.as_deref())?;
                    Some((id, path, stamp, text))
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
        if updates.is_empty() {
            continue;
        }
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        for (id, path, stamp, text) in updates {
            sqlx::query("UPDATE file_facts SET lrc_stamp=?,lrc_text=? WHERE file_id=? AND EXISTS(SELECT 1 FROM files WHERE id=file_id AND path=?)")
                .bind(stamp).bind(text).bind(id).bind(path).execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

fn sidecar(path: &Path, old: Option<&str>) -> Option<(String, Option<String>)> {
    use std::io::Read;
    let mut empty = None;
    for ext in tonearm_library::lyrics::SIDECAR_EXTENSIONS {
        let file = path.with_extension(ext);
        let Ok(meta) = file.symlink_metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let stamp = format!("{ext}:{}:{:?}", meta.len(), meta.modified().ok()?);
        if Some(stamp.as_str()) == old {
            return None;
        }
        if meta.len() > 1_048_576 {
            empty = Some((stamp, None));
            continue;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(file)
            .ok()?
            .take(1_048_576)
            .read_to_end(&mut bytes)
            .ok()?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if !text.trim().is_empty() {
            return Some((stamp, Some(text)));
        }
        empty = Some((stamp, None));
    }
    empty
}

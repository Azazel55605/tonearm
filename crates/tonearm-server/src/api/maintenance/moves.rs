//! Review external renames without writing to the library.
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
    scanner::changes::digest,
};
use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tonearm_library::{directory::read_dir_files, scan};
use utoipa::ToSchema;

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    id: String,
    from_root: i64,
    from_path: String,
    to_root: i64,
    to_path: String,
    digest: String,
    ambiguous: bool,
    offsets: sqlx::types::Json<Vec<i64>>,
    #[serde(skip)]
    file_id: i64,
    #[serde(skip)]
    old_base: String,
    #[serde(skip)]
    new_base: String,
}

async fn pending(db: &SqlitePool) -> ApiResult<Vec<Candidate>> {
    Ok(sqlx::query_as("SELECT m.id,m.file_id,f.root_id AS from_root,f.path AS from_path,m.root_id AS to_root,m.path AS to_path,m.digest,
        (count(*) OVER(PARTITION BY m.file_id)>1 OR count(*) OVER(PARTITION BY m.path)>1) AS ambiguous,
        (SELECT json_group_array(start_ms ORDER BY start_ms) FROM tracks WHERE file_id=f.id) AS offsets,
        r.path AS old_base,n.path AS new_base
        FROM move_candidates m JOIN files f ON f.id=m.file_id JOIN library_roots r ON r.id=f.root_id
        JOIN library_roots n ON n.id=m.root_id WHERE dismissed=0 ORDER BY f.path,m.path").fetch_all(db).await?)
}

/// Byte-identical files at new paths. Every match requires an explicit decision.
#[utoipa::path(get,path="/library/moves",tag="library",responses((status=200,body=Value)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    Ok(Json(json!({"moves":pending(&s.db).await?})))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
enum Action {
    Relink,
    Separate,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    ids: Vec<String>,
    action: Action,
}

fn stale() -> ApiError {
    ApiError::Conflict(
        "The move or its CUE offsets changed. Check both mounts and scan again.".into(),
    )
}
type Offsets = Vec<(i64, Option<i64>)>;

/// Re-read the destination directory once, including all CUE sheets.
fn verify(moves: &[Candidate]) -> ApiResult<HashMap<PathBuf, Offsets>> {
    let mut tracks: HashMap<PathBuf, Offsets> = HashMap::new();
    let mut seen = HashSet::new();
    for m in moves {
        let new = Path::new(&m.to_path);
        if !Path::new(&m.old_base).is_dir()
            || !matches!(Path::new(&m.from_path).try_exists(), Ok(false))
            || !new.starts_with(&m.new_base)
            || new.canonicalize().ok().as_deref() != Some(new)
            || !new.is_file()
            || digest(new).map_err(|_| stale())? != m.digest
        {
            return Err(stale());
        }
        let dir = new.parent().ok_or_else(stale)?;
        if !seen.insert(dir) {
            continue;
        }
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file() || entry.file_name().to_string_lossy().starts_with('.')
            {
                continue;
            }
            if let Some(kind) = scan::FileKind::of(&path) {
                files.push(scan::FoundFile {
                    path,
                    kind,
                    size: entry.metadata()?.len(),
                    mtime: 0,
                });
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let read = read_dir_files(&files, |p| std::fs::File::open(p));
        for t in read.tracks {
            tracks
                .entry(t.file)
                .or_default()
                .push((t.start_ms, t.end_ms));
        }
    }
    for offsets in tracks.values_mut() {
        offsets.sort_unstable();
    }
    Ok(tracks)
}

async fn relink(
    db: &mut SqliteConnection,
    m: &Candidate,
    offsets: Option<&Offsets>,
) -> ApiResult<()> {
    let current: Offsets =
        sqlx::query_as("SELECT start_ms,end_ms FROM tracks WHERE file_id=? ORDER BY start_ms")
            .bind(m.file_id)
            .fetch_all(&mut *db)
            .await?;
    if current.is_empty() || Some(&current) != offsets {
        return Err(stale());
    }
    let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM files WHERE path=?)
        OR EXISTS(SELECT 1 FROM library_excludes WHERE root_id=? AND instr(?,rtrim(path,'/')||'/')=1)
        OR EXISTS(SELECT 1 FROM root_status WHERE root_id IN (?,?) AND issue IS NOT NULL)")
        .bind(&m.to_path).bind(m.to_root).bind(&m.to_path).bind(m.from_root).bind(m.to_root).fetch_one(&mut *db).await?;
    if blocked {
        return Err(stale());
    }
    // Avoid cascading deletes from the old CUE sheet. The rescan reattaches it.
    sqlx::query("UPDATE tracks SET cue_file_id=NULL WHERE file_id=?")
        .bind(m.file_id)
        .execute(&mut *db)
        .await?;
    let count=sqlx::query("UPDATE files SET path=?,root_id=?,mtime=-1 WHERE id=? AND path=? AND EXISTS(SELECT 1 FROM move_candidates WHERE id=? AND dismissed=0)")
        .bind(&m.to_path).bind(m.to_root).bind(m.file_id).bind(&m.from_path).bind(&m.id).execute(&mut *db).await?;
    if count.rows_affected() != 1 {
        return Err(stale());
    }
    let from = Path::new(&m.from_path)
        .strip_prefix(&m.old_base)
        .map_err(|_| stale())?
        .to_string_lossy();
    let to = Path::new(&m.to_path)
        .strip_prefix(&m.new_base)
        .map_err(|_| stale())?
        .to_string_lossy();
    sqlx::query("INSERT INTO file_moves SELECT revision,?,?,?,?,?,?,? FROM download_revision")
        .bind(m.file_id)
        .bind(&m.digest)
        .bind(m.from_root)
        .bind(&*from)
        .bind(m.to_root)
        .bind(crate::api::folders::last_name(&m.new_base))
        .bind(&*to)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE playlist_entries SET file_path=? WHERE file_path=? AND start_ms IN(SELECT start_ms FROM tracks WHERE file_id=?)")
        .bind(&m.to_path).bind(&m.from_path).bind(m.file_id).execute(&mut *db).await.map_err(collision)?;
    for (offset, _) in current {
        // Each recipe can reference the same CUE file at multiple offsets.
        // Match keys, not volatile row IDs, even if an old ID was reused.
        let seeds: Vec<(String, i64)> = sqlx::query_as(
            "SELECT r.id,k.key FROM mix_recipes r, json_each(r.identities) k
             WHERE k.value=json_array(?,?)
               AND json_extract(r.recipe,'$.sources['||k.key||'].kind')='track'",
        )
        .bind(&m.from_path)
        .bind(offset)
        .fetch_all(&mut *db)
        .await?;
        for (recipe, index) in seeds {
            sqlx::query(
                "UPDATE mix_recipes SET identities=json_set(identities,?,json_array(?,?)||'') WHERE id=?",
            ).bind(format!("$[{index}]")).bind(&m.to_path).bind(offset).bind(recipe).execute(&mut *db).await?;
        }
        for query in [
            "UPDATE playlist_archive SET file_path=?1 WHERE start_ms=?2 AND file_path=?3",
            "UPDATE personal_notes SET item_key=json_array(?1,?2) WHERE kind='track' AND item_key=json_array(?3,?2)",
            "UPDATE tag_items SET item_key=json_array(?1,?2) WHERE kind='track' AND item_key=json_array(?3,?2)",
            "UPDATE bookmarks SET track_key=json_array(?1,?2) WHERE track_key=json_array(?3,?2)",
            "UPDATE library_additions SET track_key=json_array(?1,?2) WHERE track_key=json_array(?3,?2)",
            "UPDATE favourites SET item_key=json_array(?1,?2) WHERE kind='track' AND item_key=json_array(?3,?2)",
            "UPDATE broadcast_tracks SET track_key=json_array(?1,?2) WHERE track_key=json_array(?3,?2)",
            "UPDATE plays SET track_key=json_array(?1,?2) WHERE track_key=json_array(?3,?2)",
            "UPDATE radio_stations SET seed_key=json_array(?1,?2) WHERE seed_key=json_array(?3,?2) AND station->>'$.seed.kind'='track'",
        ] {
            sqlx::query(query)
                .bind(&m.to_path)
                .bind(offset)
                .bind(&m.from_path)
                .execute(&mut *db)
                .await
                .map_err(collision)?;
        }
    }
    Ok(())
}

fn collision(error: sqlx::Error) -> ApiError {
    if error
        .as_database_error()
        .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
    {
        ApiError::Conflict(
            "Both paths already have saved entries. Resolve the duplicate first.".into(),
        )
    } else {
        error.into()
    }
}

// A folder identity moves only if every audio file in that subtree moves to
// the same relative structure. A single renamed track never moves its siblings.
async fn folders(db: &mut SqliteConnection, moves: &[Candidate]) -> ApiResult<()> {
    let mut groups = BTreeMap::new();
    for m in moves {
        let mut old = Path::new(&m.from_path).parent();
        let mut new = Path::new(&m.to_path).parent();
        while let (Some(a), Some(b)) = (old, new) {
            if a == b || a == Path::new(&m.old_base) || b == Path::new(&m.new_base) {
                break;
            }
            let entry = groups.entry((m.from_root, a)).or_insert(Some((m, b)));
            if entry.is_some_and(|(_, path)| path != b) {
                *entry = None;
            }
            if a.file_name() != b.file_name() {
                break;
            }
            old = a.parent();
            new = b.parent();
        }
    }
    let mut handled = Vec::<&Path>::new();
    for ((root, dir), target) in groups {
        let Some((m, new)) = target else { continue };
        if handled.iter().any(|d| dir.starts_with(d)) {
            continue;
        }
        let abs = dir.to_string_lossy();
        let left:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM files WHERE root_id=? AND kind='audio' AND instr(dir,?||'/')=1)").bind(root).bind(&*abs).fetch_one(&mut *db).await?;
        if left {
            continue;
        }
        let from = dir
            .strip_prefix(&m.old_base)
            .map_err(|_| stale())?
            .to_string_lossy();
        let to = new
            .strip_prefix(&m.new_base)
            .map_err(|_| stale())?
            .to_string_lossy();
        sqlx::query(
            "UPDATE folder_settings SET root_id=?1,path=?2||substr(path,length(?3)+1)
            WHERE root_id=?4 AND (path=?3 OR instr(path,?3||'/')=1)",
        )
        .bind(m.to_root)
        .bind(&*to)
        .bind(&*from)
        .bind(root)
        .execute(&mut *db)
        .await
        .map_err(collision)?;
        sqlx::query("UPDATE radio_stations SET seed_key=?1,station=json_set(station,'$.seed.rootId',?2,'$.seed.path',?3||substr(station->>'$.seed.path',length(?4)+1))
            WHERE seed_key=?5 AND station->>'$.seed.kind'='folder' AND (station->>'$.seed.path'=?4 OR instr(station->>'$.seed.path',?4||'/')=1)")
            .bind(&m.new_base).bind(m.to_root).bind(&*to).bind(&*from).bind(&m.old_base).execute(&mut *db).await?;
        let seeds: Vec<(String,i64,String)>=sqlx::query_as(
            "SELECT r.id,j.key,j.value->>'$.path' FROM mix_recipes r,json_each(r.recipe,'$.sources') j
             WHERE j.value->>'$.kind'='folder' AND json_extract(r.identities,'$['||j.key||']')=?1
               AND (j.value->>'$.path'=?2 OR instr(j.value->>'$.path',?2||'/')=1)",
        ).bind(&m.old_base).bind(&*from).fetch_all(&mut *db).await?;
        for (recipe, index, path) in seeds {
            let at = format!("$.sources[{index}]");
            sqlx::query(
                "UPDATE mix_recipes SET identities=json_set(identities,?,?),
                 recipe=json_set(recipe,?,?,?,?) WHERE id=?",
            )
            .bind(format!("$[{index}]"))
            .bind(&m.new_base)
            .bind(format!("{at}.rootId"))
            .bind(m.to_root)
            .bind(format!("{at}.path"))
            .bind(format!("{to}{}", &path[from.len()..]))
            .bind(recipe)
            .execute(&mut *db)
            .await?;
        }
        sqlx::query("UPDATE OR REPLACE local_covers SET folder=?1||substr(folder,length(?2)+1) WHERE folder=?2 OR instr(folder,?2||'/')=1")
            .bind(new.to_string_lossy().as_ref()).bind(&*abs).execute(&mut *db).await?;
        sqlx::query("UPDATE albums SET folder=?1||substr(folder,length(?2)+1) WHERE folder=?2 OR instr(folder,?2||'/')=1")
            .bind(new.to_string_lossy().as_ref()).bind(&*abs).execute(&mut *db).await?;
        sqlx::query("UPDATE download_revision SET revision=revision+1")
            .execute(&mut *db)
            .await?;
        sqlx::query("INSERT INTO folder_moves SELECT revision,?,?,?,? FROM download_revision")
            .bind(root)
            .bind(&*from)
            .bind(m.to_root)
            .bind(&*to)
            .execute(&mut *db)
            .await?;
        handled.push(dir);
    }
    Ok(())
}

/// Confirm one-to-one matches together, or explicitly treat them as unrelated.
#[utoipa::path(post,path="/library/moves",tag="library",request_body=Decision,responses((status=200,body=Value),(status=409)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn decide(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<Decision>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    let guard = s.scanner.current.lock().await;
    if guard.is_some() {
        return Err(ApiError::Conflict("Wait for the scan to finish.".into()));
    }
    let ids: HashSet<_> = body.ids.iter().collect();
    let moves: Vec<_> = pending(&s.db)
        .await?
        .into_iter()
        .filter(|m| ids.contains(&m.id))
        .collect();
    if moves.is_empty() || moves.len() != body.ids.len() {
        return Err(stale());
    }
    match body.action {
        Action::Separate => {
            let mut tx = s.db.begin().await?;
            for m in &moves {
                sqlx::query("UPDATE move_candidates SET dismissed=1 WHERE id=?")
                    .bind(&m.id)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
        }
        Action::Relink => {
            let mut from = HashSet::new();
            let mut to = HashSet::new();
            if moves
                .iter()
                .any(|m| !from.insert(m.file_id) || !to.insert(m.to_path.clone()))
            {
                return Err(ApiError::BadRequest(
                    "Choose a single destination per source and vice versa.".into(),
                ));
            }
            let (moves, tracks) = tokio::task::spawn_blocking(move || {
                let result = verify(&moves);
                (moves, result)
            })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
            let tracks = tracks?;
            let mut tx = s.db.begin_with("BEGIN IMMEDIATE").await?;
            for m in &moves {
                relink(&mut tx, m, tracks.get(Path::new(&m.to_path))).await?;
            }
            folders(&mut tx, &moves).await?;
            tx.commit().await?;
        }
    }
    drop(guard);
    let id = s.scanner.start(false, Some(p.user_id)).await?;
    Ok(Json(json!({"scanId":id,"reviewed":ids.len()})))
}

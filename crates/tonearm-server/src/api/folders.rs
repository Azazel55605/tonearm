//! The folder view, excluded subfolders and choosing folders on the server.
//!
//! Folders are addressed by library folder id and a path relative to it, so
//! listeners never see where music lives on the server's disk. Every file
//! row has a `dir` column (its folder, ending in `/`); a folder's subtree is
//! the index range `[prefix, prefix-without-slash + "0")`, because `0` sorts
//! right after `/`.

use std::collections::BTreeMap;
use std::path::{Path as FsPath, PathBuf};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::IntoParams;

use super::dto::{
    Folder, FolderListing, FolderRef, LibraryExclude, NewRoot, ServerDir, ServerDirListing, Track,
};
use super::library::{TrackRow, track_dto};
use crate::AppState;
use crate::auth::{Principal, Role, Scope};
use crate::db::now;
use crate::error::{ApiError, ApiResult, ErrorBody};

/// Most folders listed when choosing a folder on the server.
const MAX_SERVER_DIRS: usize = 2000;

/// `folder` with a trailing slash, as stored in `files.dir`.
fn dir_prefix(folder: &str) -> String {
    if folder.ends_with('/') {
        folder.to_owned()
    } else {
        format!("{folder}/")
    }
}

/// `dir` (a file's folder, ending in `/`) relative to the library folder `root`.
pub(crate) fn relative_dir(dir: &str, root: &str) -> String {
    dir.strip_prefix(&dir_prefix(root))
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_owned()
}

/// The exclusive upper bound of the subtree under `prefix` (which ends in `/`).
fn subtree_end(prefix: &str) -> String {
    format!("{}0", &prefix[..prefix.len() - 1])
}

/// Normalises a path relative to a library folder: no empty or `.` parts, and
/// no `..`.
///
/// # Errors
/// Bad request if the path tries to leave the library folder.
pub fn clean_relative(path: &str) -> ApiResult<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                return Err(ApiError::BadRequest(
                    "Folder paths can't contain \"..\".".into(),
                ));
            }
            p => parts.push(p),
        }
    }
    Ok(parts.join("/"))
}

pub(crate) fn last_name(path: &str) -> String {
    FsPath::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Tracks and a cover for one folder that holds tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DirStat {
    dir: String,
    tracks: i64,
    artwork: Option<i64>,
}

/// Totals for a folder or one of its children.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Rollup {
    tracks: i64,
    /// The cover of the first folder inside (in path order) that has one.
    artwork: Option<i64>,
}

impl Rollup {
    fn add(&mut self, d: &DirStat) {
        self.tracks += d.tracks;
        self.artwork = self.artwork.or(d.artwork);
    }
}

/// Rolls folder stats up to `prefix` itself and to each of its direct
/// children. `dirs` must be in path order, so covers come from the nearest
/// album folder: the folder's own cover first, then the first one below.
fn rollup(prefix: &str, dirs: &[DirStat]) -> (Rollup, BTreeMap<String, Rollup>) {
    let mut here = Rollup {
        tracks: 0,
        artwork: dirs
            .iter()
            .find(|d| d.dir == prefix)
            .and_then(|d| d.artwork),
    };
    let mut children: BTreeMap<String, Rollup> = BTreeMap::new();
    for d in dirs {
        here.add(d);
        if let Some(rest) = d.dir.strip_prefix(prefix)
            && let Some(child) = rest.split('/').next().filter(|c| !c.is_empty())
        {
            children.entry(child.to_owned()).or_default().add(d);
        }
    }
    (here, children)
}

/// The top of the folder view: one entry per library folder.
async fn top_level(state: &AppState) -> ApiResult<FolderListing> {
    let roots = sqlx::query!(
        r#"SELECT r.id AS "id!", r.path,
             (SELECT COUNT(*) FROM tracks t JOIN files f ON f.id = t.file_id
              WHERE f.root_id = r.id) AS "tracks!: i64",
             (SELECT al.artwork_id FROM files f
                JOIN tracks t ON t.file_id = f.id
                JOIN albums al ON al.id = t.album_id
              WHERE f.root_id = r.id AND al.artwork_id IS NOT NULL
              ORDER BY f.dir LIMIT 1) AS "artwork: i64"
           FROM library_roots r ORDER BY r.path"#
    )
    .fetch_all(&state.db)
    .await?;
    Ok(FolderListing {
        folder: None,
        parents: Vec::new(),
        folders: roots
            .into_iter()
            .map(|r| Folder {
                settings: None,
                root_id: r.id,
                path: String::new(),
                name: last_name(&r.path),
                track_count: r.tracks,
                artwork_id: r.artwork,
            })
            .collect(),
        tracks: Vec::new(),
    })
}

/// The folders above `parts` (a path inside the library folder), outermost
/// first; empty at the library folder itself.
fn breadcrumbs(root_id: i64, root_path: &str, parts: &[&str]) -> Vec<FolderRef> {
    if parts.is_empty() {
        return Vec::new();
    }
    let mut out = vec![FolderRef {
        root_id,
        path: String::new(),
        name: last_name(root_path),
    }];
    for i in 1..parts.len() {
        out.push(FolderRef {
            root_id,
            path: parts[..i].join("/"),
            name: parts[i - 1].to_owned(),
        });
    }
    out
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FolderQuery {
    /// Library folder id. Leave out to list the library folders.
    pub root: Option<i64>,
    /// Path inside the library folder, e.g. `Artist/Album`. Leave out for its top.
    pub path: Option<String>,
}

/// Browses the library by folder: subfolders with track counts, and the
/// tracks directly inside.
#[utoipa::path(get, path = "/library/folders", tag = "library", params(FolderQuery),
    responses((status = 200, body = FolderListing), (status = 400, body = ErrorBody),
              (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn list_folders(
    State(state): State<AppState>,
    p: Principal,
    Query(q): Query<FolderQuery>,
) -> ApiResult<Json<FolderListing>> {
    p.require(Scope::Read)?;
    let Some(root_id) = q.root else {
        return super::maintenance::decorate(&state, top_level(&state).await?).await;
    };

    let root_path = sqlx::query_scalar!("SELECT path FROM library_roots WHERE id = ?", root_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("library folder"))?;
    let rel = clean_relative(q.path.as_deref().unwrap_or(""))?;
    let base = dir_prefix(&root_path);
    let prefix = if rel.is_empty() {
        base
    } else {
        format!("{base}{rel}/")
    };
    let end = subtree_end(&prefix);

    let dirs: Vec<DirStat> = sqlx::query!(
        r#"SELECT f.dir AS "dir!: String", COUNT(t.id) AS "n!: i64",
             MIN(al.artwork_id) AS "artwork: i64"
           FROM files f
             JOIN tracks t ON t.file_id = f.id
             JOIN albums al ON al.id = t.album_id
           WHERE f.root_id = ? AND f.dir >= ? AND f.dir < ?
           GROUP BY f.dir ORDER BY f.dir"#,
        root_id,
        prefix,
        end
    )
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|r| DirStat {
        dir: r.dir,
        tracks: r.n,
        artwork: r.artwork,
    })
    .collect();
    let (here, children) = rollup(&prefix, &dirs);
    let total = here.tracks;
    if total == 0 && !rel.is_empty() {
        return Err(ApiError::NotFound("folder"));
    }

    let mut folders: Vec<Folder> = children
        .into_iter()
        .map(|(name, r)| Folder {
            settings: None,
            root_id,
            path: if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            },
            name,
            track_count: r.tracks,
            artwork_id: r.artwork,
        })
        .collect();
    folders.sort_by_key(|f| f.name.to_lowercase());

    let rows: Vec<TrackRow> = sqlx::query_as(
        "SELECT td.* FROM track_details td JOIN files f ON f.id = td.file_id
         WHERE f.dir = ?
         ORDER BY td.album_title COLLATE NOCASE, td.album_id, COALESCE(td.disc_number, 1),
                  COALESCE(td.track_number, 1000000), td.start_ms, td.path",
    )
    .bind(&prefix)
    .fetch_all(&state.db)
    .await?;
    let admin = p.role == Role::Admin;

    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    let parents = breadcrumbs(root_id, &root_path, &parts);
    let folder = Folder {
        settings: None,
        root_id,
        name: parts
            .last()
            .map_or_else(|| last_name(&root_path), |name| (*name).to_owned()),
        path: rel,
        track_count: total,
        artwork_id: here.artwork,
    };
    super::maintenance::decorate(
        &state,
        FolderListing {
            folder: Some(folder),
            parents,
            folders,
            tracks: rows.into_iter().map(|t| track_dto(t, admin)).collect(),
        },
    )
    .await
}

/// Most tracks returned for one folder with everything below it.
const MAX_FOLDER_TRACKS: i64 = 5000;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FolderTracksQuery {
    /// Apply folder playback order and recursion. Downloads always use the complete tree.
    pub playback: Option<bool>,
    /// Library folder id.
    pub root: i64,
    /// Path inside the library folder. Leave out for all of it.
    pub path: Option<String>,
    /// Number of tracks to skip. Each page contains up to 5000 tracks.
    pub offset: Option<u32>,
}

/// Every track in a folder and its subfolders, in folder then album order,
/// for playing or queueing a whole folder. At most 5000.
#[utoipa::path(get, path = "/library/folders/tracks", tag = "library", params(FolderTracksQuery),
    responses((status = 200, body = Vec<Track>), (status = 400, body = ErrorBody),
              (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn folder_tracks(
    State(state): State<AppState>,
    p: Principal,
    Query(q): Query<FolderTracksQuery>,
) -> ApiResult<Json<Vec<Track>>> {
    p.require(Scope::Read)?;
    let root_path: String = sqlx::query_scalar("SELECT path FROM library_roots WHERE id = ?")
        .bind(q.root)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("library folder"))?;
    let rel = clean_relative(q.path.as_deref().unwrap_or(""))?;
    let base = dir_prefix(&root_path);
    let prefix = if rel.is_empty() {
        base
    } else {
        format!("{base}{rel}/")
    };
    let end = subtree_end(&prefix);
    let defaults: Option<(bool, String)> = if q.playback == Some(true) {
        sqlx::query_as(
            "SELECT recursive,play_order FROM folder_settings WHERE root_id=? AND path=?",
        )
        .bind(q.root)
        .bind(&rel)
        .fetch_optional(&state.db)
        .await?
    } else {
        None
    };
    let rows: Vec<TrackRow> = sqlx::query_as(
        "SELECT td.* FROM track_details td JOIN files f ON f.id = td.file_id
         WHERE f.root_id = ? AND f.dir >= ? AND f.dir < ? AND (? OR f.dir=?)
         ORDER BY f.dir, CASE WHEN ? THEN td.path END COLLATE NOCASE,td.album_title COLLATE NOCASE, td.album_id,
                  COALESCE(td.disc_number, 1), COALESCE(td.track_number, 1000000),
                  td.start_ms, td.path, td.id
         LIMIT ? OFFSET ?",
    )
    .bind(q.root)
    .bind(&prefix)
    .bind(&end)
    .bind(defaults.as_ref().is_none_or(|(recursive,_)|*recursive))
    .bind(&prefix)
    .bind(defaults.is_some_and(|(_,order)|order=="filename"))
    .bind(MAX_FOLDER_TRACKS)
    .bind(q.offset.unwrap_or_default())
    .fetch_all(&state.db)
    .await?;
    if rows.is_empty() && !rel.is_empty() && q.offset.unwrap_or_default() == 0 {
        return Err(ApiError::NotFound("folder"));
    }
    let admin = p.role == Role::Admin;
    Ok(Json(
        rows.into_iter().map(|t| track_dto(t, admin)).collect(),
    ))
}

/// The library folder a track's file is in, for "Show in folder".
#[utoipa::path(get, path = "/tracks/{id}/folder", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = FolderRef), (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn track_folder(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<FolderRef>> {
    p.require(Scope::Read)?;
    let (root_id, dir, root): (i64, String, String) = sqlx::query_as(
        "SELECT f.root_id, f.dir, r.path FROM tracks t JOIN files f ON f.id = t.file_id
           JOIN library_roots r ON r.id = f.root_id
         WHERE t.id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("track"))?;
    let rel = relative_dir(&dir, &root);
    let name = if rel.is_empty() {
        last_name(&root)
    } else {
        last_name(&rel)
    };
    Ok(Json(FolderRef {
        root_id,
        path: rel,
        name,
    }))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BrowseQuery {
    /// An absolute path on the server. Defaults to `/`.
    pub path: Option<String>,
}

fn read_server_dir(path: &FsPath) -> Result<ServerDirListing, String> {
    let path = std::fs::canonicalize(path).map_err(|_| {
        format!(
            "{} doesn't exist or can't be read by the server.",
            path.display()
        )
    })?;
    let entries = std::fs::read_dir(&path)
        .map_err(|_| format!("{} can't be read by the server.", path.display()))?;
    let mut dirs = Vec::new();
    let mut truncated = false;
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // Follows symlinks, so linked folders can be chosen too.
        if name.starts_with('.') || !entry.path().is_dir() {
            continue;
        }
        if dirs.len() == MAX_SERVER_DIRS {
            truncated = true;
            break;
        }
        dirs.push(ServerDir {
            path: entry.path().to_string_lossy().into_owned(),
            name,
        });
    }
    dirs.sort_by_key(|d| d.name.to_lowercase());
    Ok(ServerDirListing {
        parent: path.parent().map(|p| p.to_string_lossy().into_owned()),
        path: path.to_string_lossy().into_owned(),
        dirs,
        truncated,
    })
}

/// Lists folders on the server's disk, to choose library folders and
/// subfolders to exclude. Hidden folders are left out.
#[utoipa::path(get, path = "/server/folders", tag = "library", params(BrowseQuery),
    responses((status = 200, body = ServerDirListing), (status = 400, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn browse_server(
    p: Principal,
    Query(q): Query<BrowseQuery>,
) -> ApiResult<Json<ServerDirListing>> {
    p.require(Scope::Admin)?;
    let path = PathBuf::from(q.path.as_deref().map_or("/", str::trim));
    if !path.is_absolute() {
        return Err(ApiError::BadRequest(
            "Use a full path, starting with /.".into(),
        ));
    }
    tokio::task::spawn_blocking(move || read_server_dir(&path))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map(Json)
        .map_err(ApiError::BadRequest)
}

/// Excludes a subfolder of a library folder. What was indexed from it leaves
/// the library now, and scans skip it until the exclusion is removed.
#[utoipa::path(post, path = "/library/roots/{id}/excludes", tag = "library",
    params(("id" = i64, Path)), request_body = NewRoot,
    responses((status = 201, body = LibraryExclude), (status = 400, body = ErrorBody),
              (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn add_exclude(
    State(state): State<AppState>,
    p: Principal,
    Path(root_id): Path<i64>,
    Json(body): Json<NewRoot>,
) -> ApiResult<(StatusCode, Json<LibraryExclude>)> {
    p.require(Scope::Admin)?;
    if state.scanner.running().await.is_some() {
        return Err(ApiError::Conflict(
            "Wait for the scan to finish, then try again.".into(),
        ));
    }
    let root = sqlx::query_scalar!("SELECT path FROM library_roots WHERE id = ?", root_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("library folder"))?;
    let root = PathBuf::from(root);

    // Relative paths are inside the library folder.
    let raw = root.join(body.path.trim());
    let path = tokio::fs::canonicalize(&raw).await.map_err(|_| {
        ApiError::BadRequest(format!(
            "{} doesn't exist or can't be read by the server.",
            raw.display()
        ))
    })?;
    if path == root || !path.starts_with(&root) {
        return Err(ApiError::BadRequest(format!(
            "Choose a folder inside {}.",
            root.display()
        )));
    }
    if !path.is_dir() {
        return Err(ApiError::BadRequest(format!(
            "{} isn't a folder.",
            path.display()
        )));
    }
    let path_str = path
        .to_str()
        .ok_or_else(|| ApiError::BadRequest("The folder name isn't valid UTF-8.".into()))?
        .to_owned();
    let existing = sqlx::query_scalar!(
        "SELECT path FROM library_excludes WHERE root_id = ?",
        root_id
    )
    .fetch_all(&state.db)
    .await?;
    if let Some(outer) = existing.iter().find(|e| path.starts_with(e)) {
        return Err(ApiError::Conflict(if *outer == path_str {
            format!("{path_str} is already excluded.")
        } else {
            format!("{outer} is already excluded, and this folder is inside it.")
        }));
    }

    let prefix = dir_prefix(&path_str);
    let end = subtree_end(&prefix);
    let now = now();
    let mut tx = state.db.begin().await?;
    // A wider exclusion replaces narrower ones inside it.
    sqlx::query!(
        "DELETE FROM library_excludes WHERE root_id = ? AND path >= ? AND path < ?",
        root_id,
        prefix,
        end
    )
    .execute(&mut *tx)
    .await?;
    let id = sqlx::query_scalar!(
        r#"INSERT INTO library_excludes (root_id, path, created_at) VALUES (?, ?, ?)
           RETURNING id AS "id!""#,
        root_id,
        path_str,
        now
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM files WHERE root_id = ? AND dir >= ? AND dir < ?",
        root_id,
        prefix,
        end
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    state.scanner.clean_up_now().await?;
    Ok((
        StatusCode::CREATED,
        Json(LibraryExclude {
            id,
            root_id,
            path: path_str,
            created_at: now,
        }),
    ))
}

/// Stops excluding a subfolder. The next scan adds its music back.
#[utoipa::path(delete, path = "/library/excludes/{id}", tag = "library",
    params(("id" = i64, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn delete_exclude(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    let n = sqlx::query!("DELETE FROM library_excludes WHERE id = ?", id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("excluded folder"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_stay_inside() {
        assert_eq!(clean_relative("/A//B/./C/").unwrap(), "A/B/C");
        assert_eq!(clean_relative("").unwrap(), "");
        assert!(clean_relative("A/../../etc").is_err());
    }

    #[test]
    fn subtree_ranges_exclude_lookalike_siblings() {
        let prefix = dir_prefix("/music/Skip");
        let end = subtree_end(&prefix);
        let inside = |d: &str| d >= prefix.as_str() && d < end.as_str();
        assert!(inside("/music/Skip/"));
        assert!(inside("/music/Skip/Inner/"));
        assert!(!inside("/music/Skipped/"));
        assert!(!inside("/music/Skip-2/"));
        assert!(!inside("/music/"));
    }

    #[test]
    fn counts_and_covers_roll_up_to_direct_children() {
        let d = |dir: &str, tracks, artwork| DirStat {
            dir: dir.to_owned(),
            tracks,
            artwork,
        };
        let dirs = [
            d("/m/", 1, None),
            d("/m/A/", 2, None),
            d("/m/A/x/", 3, Some(7)),
            d("/m/A/y/", 1, Some(8)),
            d("/m/B/", 4, Some(9)),
        ];
        let (here, children) = rollup("/m/", &dirs);
        assert_eq!(
            here,
            Rollup {
                tracks: 11,
                artwork: Some(7)
            }
        );
        assert_eq!(
            children.into_iter().collect::<Vec<_>>(),
            [
                (
                    "A".to_owned(),
                    Rollup {
                        tracks: 6,
                        artwork: Some(7)
                    }
                ),
                (
                    "B".to_owned(),
                    Rollup {
                        tracks: 4,
                        artwork: Some(9)
                    }
                ),
            ]
        );
        // A folder's own cover beats one further down.
        let (here, _) = rollup("/m/A/", &[d("/m/A/", 1, Some(3)), d("/m/A/x/", 1, Some(1))]);
        assert_eq!(here.artwork, Some(3));
    }
}

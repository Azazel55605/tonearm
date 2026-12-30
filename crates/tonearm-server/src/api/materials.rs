//! Album material is enumerated from indexed tracks. Never accept a path or a remote URL.
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path as Param, Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tonearm_library::materials::{self, Collection, Item, Kind, Local, Picture};
use utoipa::IntoParams;

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub(super) struct Options {
    /// Include additional images for the matched release if online art is enabled.
    archive: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct MusicFile {
    root: String,
    path: String,
    pictures: Option<sqlx::types::Json<Vec<Picture>>>,
}

fn allowed(path: &Path, root: &Path, excluded: &[PathBuf]) -> bool {
    path.starts_with(root)
        && path.canonicalize().as_deref().is_ok_and(|p| p == path)
        && !excluded.iter().any(|e| path.starts_with(e))
}

fn sidecars(
    dir: &Path,
    root: &str,
    excluded: &[PathBuf],
    title: &str,
    in_art: bool,
    out: &mut Collection,
) {
    if !allowed(dir, Path::new(root), excluded) {
        return;
    }
    let Ok(files) = fs::read_dir(dir) else { return };
    for f in files.flatten() {
        if f.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = f.path();
        let Ok(kind) = f.file_type() else { continue };
        if !in_art && kind.is_dir() && materials::art_folder(&path) {
            sidecars(&path, root, excluded, title, true, out);
            continue;
        }
        if !kind.is_file() || excluded.iter().any(|e| path.starts_with(e)) {
            continue;
        }
        let Some(locator) = path.to_str() else {
            continue;
        };
        if let Ok(meta) = f.metadata() {
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_nanos()).ok())
                .unwrap_or_default();
            out.file(root, locator, &path, title, in_art, (meta.len(), modified));
        }
    }
}

async fn local(
    state: &AppState,
    id: i64,
    requested: Option<String>,
) -> ApiResult<(Vec<Item>, Option<Vec<u8>>)> {
    let title: String = sqlx::query_scalar("SELECT title FROM albums WHERE id=?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("album"))?;
    let tracks: Vec<MusicFile> = sqlx::query_as(
        "SELECT DISTINCT r.path AS root,f.path,x.pictures FROM tracks t
         JOIN files f ON f.id=t.file_id JOIN library_roots r ON r.id=f.root_id
         LEFT JOIN track_extras x ON x.track_id=t.id WHERE t.album_id=? ORDER BY f.path",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let mut dirs = BTreeSet::new();
    for f in &tracks {
        if let Some(dir) = Path::new(&f.path).parent() {
            dirs.insert((f.root.clone(), dir.to_owned()));
            if materials::is_disc(dir)
                && let Some(parent) = dir.parent()
                && parent.starts_with(&f.root)
            {
                dirs.insert((f.root.clone(), parent.to_owned()));
            }
        }
    }
    // A generic back.jpg in a mixed folder cannot be attributed to one edition.
    let folder_keys: Vec<_> = dirs
        .iter()
        .map(|(_, d)| format!("{}/", d.to_string_lossy().trim_end_matches('/')))
        .collect();
    let mixed: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT f.dir FROM files f JOIN tracks t ON t.file_id=f.id
         WHERE f.dir IN (SELECT value FROM json_each(?)) AND t.album_id<>?",
    )
    .bind(sqlx::types::Json(folder_keys))
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let mixed: BTreeSet<_> = mixed.into_iter().map(PathBuf::from).collect();
    let excluded: Vec<PathBuf> =
        sqlx::query_scalar::<_, String>("SELECT path FROM library_excludes")
            .fetch_all(&state.db)
            .await?
            .into_iter()
            .map(PathBuf::from)
            .collect();
    tokio::task::spawn_blocking(move || {
        let mut out = Collection::default();
        for f in tracks {
            let path = Path::new(&f.path);
            if let Some(pics) = f.pictures
                && !pics.is_empty()
                && allowed(path, Path::new(&f.root), &excluded)
            {
                out.embedded(&f.root, &f.path, pics.0);
            }
        }
        for (root, dir) in dirs {
            if !mixed.contains(&dir) {
                sidecars(&dir, &root, &excluded, &title, false, &mut out);
            }
        }
        let mut bytes = None;
        let mut items = Vec::new();
        for file in out.sorted() {
            if requested.as_ref() == Some(&file.item.id) {
                bytes = Some(read(&file, &excluded)?);
            }
            items.push(file.item);
        }
        Ok((items, bytes))
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?
}

fn read(local: &Local, excluded: &[PathBuf]) -> ApiResult<Vec<u8>> {
    let path = Path::new(&local.locator);
    let missing = ApiError::NotFound("album material");
    if !allowed(path, Path::new(&local.root), excluded) || !path.is_file() {
        return Err(missing);
    }
    fs::File::open(path)
        .and_then(|file| local.read(file))
        .map_err(|_| missing)
}

/// Files and embedded artwork first. Request the exact edition separately with archive=true.
#[utoipa::path(get,path="/albums/{id}/materials",tag="library",params(("id"=i64,Path),Options),
    responses((status=200,body=Object)),security(("bearer"=["read"]),("cookie"=[])))]
pub(super) async fn list(
    State(s): State<AppState>,
    p: Principal,
    Param(id): Param<i64>,
    Query(opts): Query<Options>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Read)?;
    let (mut items, _) = local(&s, id, None).await?;
    let release = s.enrichment.edition(id).await?;
    let status = if !s.enrichment.settings().await?.cover_art {
        "disabled"
    } else if let Some(edition) = &release {
        if opts.archive == Some(true) {
            let (status, pages) = s.enrichment.scans(id, edition).await?;
            items.extend(pages.into_iter().map(|p| p.item));
            status
        } else {
            "pending"
        }
    } else {
        "unmatched"
    };
    Ok(Json(
        json!({"albumId":id,"items":items,"releaseId":release,"archiveStatus":status}),
    ))
}

/// Read one album image, UTF-8 liner note or PDF by its opaque item ID.
#[utoipa::path(get,path="/albums/{id}/materials/{item}",tag="library",params(("id"=i64,Path),("item"=String,Path)),
    responses((status=200,content_type="application/octet-stream",body=Vec<u8>)),security(("bearer"=["read"]),("cookie"=[])))]
pub(super) async fn file(
    State(s): State<AppState>,
    p: Principal,
    Param((id, item)): Param<(i64, String)>,
) -> ApiResult<Response> {
    p.require(Scope::Read)?;
    let missing = || ApiError::NotFound("album material");
    if !materials::valid_key(&item) {
        return Err(missing());
    }
    let (items, bytes) = local(&s, id, Some(item.clone())).await?;
    let (info, bytes) = if let Some(bytes) = bytes {
        (
            items
                .into_iter()
                .find(|f| f.id == item)
                .ok_or_else(missing)?,
            bytes,
        )
    } else {
        let release = s.enrichment.edition(id).await?.ok_or_else(missing)?;
        let (_, pages) = s.enrichment.scans(id, &release).await?;
        let page = pages
            .into_iter()
            .find(|f| f.item.id == item)
            .ok_or_else(missing)?;
        let bytes = s
            .enrichment
            .page_bytes(id, &release, &page, &s.settings.paths.cache_dir)
            .await?;
        (page.item, bytes)
    };
    let disposition = if info.kind == Kind::Pdf {
        "attachment; filename=\"booklet.pdf\""
    } else {
        "inline"
    };
    Ok((
        [
            (header::CONTENT_TYPE, info.mime.as_str()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox",
            ),
        ],
        bytes,
    )
        .into_response())
}

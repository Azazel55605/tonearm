//! Server library management. Absolute paths and all writes require admin.
mod backups;
mod editions;
mod health;
mod moves;

use super::dto::{FolderListing, FolderSettings};
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::IntoParams;
use utoipa_axum::{router::OpenApiRouter, routes};

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(moves::list, moves::decide))
        .routes(routes!(settings))
        .routes(routes!(backups::list, backups::save, backups::create))
        .routes(routes!(backups::preview))
        .routes(routes!(editions::list, editions::save))
        .routes(routes!(editions::remove))
        .routes(routes!(editions::compare))
        .routes(routes!(editions::split))
        .routes(routes!(editions::undo_split))
        .routes(routes!(health::report))
        .routes(routes!(health::dismiss))
        .routes(routes!(activity))
}

pub(super) async fn decorate(
    s: &AppState,
    mut listing: FolderListing,
) -> ApiResult<Json<FolderListing>> {
    let settings: Vec<FolderSettings> =
        sqlx::query_as("SELECT * FROM folder_settings WHERE ?1 IS NULL OR root_id=?1")
            .bind(listing.folder.as_ref().map(|f| f.root_id))
            .fetch_all(&s.db)
            .await?;
    let by_path: std::collections::HashMap<_, _> = settings
        .into_iter()
        .map(|v| ((v.root_id, v.path.clone()), v))
        .collect();
    for folder in listing.folder.iter_mut().chain(&mut listing.folders) {
        if let Some(v) = by_path.get(&(folder.root_id, folder.path.clone())) {
            folder.artwork_id = v.artwork_id.or(folder.artwork_id);
            folder.settings = Some(v.clone());
        }
    }
    Ok(Json(listing))
}

/// Replace one folder's catalog overrides. Exclusions only affect automatic discovery.
#[utoipa::path(put,path="/library/folders/settings",tag="library",request_body=FolderSettings,responses((status=200,body=FolderSettings)),security(("bearer"=["admin"]),("cookie"=[])))]
async fn settings(
    State(s): State<AppState>,
    p: Principal,
    Json(mut f): Json<FolderSettings>,
) -> ApiResult<Json<FolderSettings>> {
    p.require(Scope::Admin)?;
    f.path = super::folders::clean_relative(&f.path)?;
    f.description = f.description.trim().to_owned();
    if f.description.chars().count() > 2000
        || !matches!(f.play_order.as_str(), "album" | "filename")
    {
        return Err(ApiError::BadRequest(
            "Choose album or filename order and a description of at most 2000 characters.".into(),
        ));
    }
    let mut tx = s.db.begin_with("BEGIN IMMEDIATE").await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM library_roots r WHERE r.id=?1 AND (?2='' OR EXISTS(
        SELECT 1 FROM files WHERE root_id=?1 AND instr(dir,rtrim(r.path,'/')||'/'||?2||'/')=1)))",
    )
    .bind(f.root_id)
    .bind(&f.path)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(ApiError::NotFound("folder"));
    }
    if let Some(id) = f.artwork_id
        && sqlx::query_scalar::<_, i64>("SELECT id FROM artwork WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .is_none()
    {
        return Err(ApiError::NotFound("artwork"));
    }
    sqlx::query("INSERT OR REPLACE INTO folder_settings(root_id,path,description,artwork_id,play_order,recursive,shuffle,excluded) VALUES(?,?,?,?,?,?,?,?)")
        .bind(f.root_id).bind(&f.path).bind(&f.description).bind(f.artwork_id).bind(&f.play_order)
        .bind(f.recursive).bind(f.shuffle).bind(f.excluded).execute(&mut *tx).await?;
    sqlx::query("UPDATE download_revision SET revision=revision+1")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(f))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
struct Activity {
    root: Option<i64>,
    path: Option<String>,
    before: Option<i64>,
    limit: Option<u32>,
}

/// Recent file changes and the result of the last walk of each root.
#[utoipa::path(get,path="/library/folders/activity",tag="library",params(Activity),responses((status=200,body=Value)),security(("bearer"=["admin"]),("cookie"=[])))]
async fn activity(
    State(s): State<AppState>,
    p: Principal,
    Query(q): Query<Activity>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    let path = super::folders::clean_relative(q.path.as_deref().unwrap_or_default())?;
    let roots: Vec<sqlx::types::Json<Value>> = sqlx::query_scalar(
        "SELECT json_object('rootId',r.id,'path',r.path,'checkedAt',rs.checked_at,'issue',rs.issue)
        FROM library_roots r LEFT JOIN root_status rs ON rs.root_id=r.id ORDER BY r.id",
    )
    .fetch_all(&s.db)
    .await?;
    let changes:Vec<sqlx::types::Json<Value>>=sqlx::query_scalar("SELECT json_object('id',c.id,'rootId',c.root_id,'path',c.path,'previous',c.previous,'kind',c.kind,'at',c.at)
        FROM folder_changes c JOIN library_roots r ON r.id=c.root_id WHERE (?1 IS NULL OR c.root_id=?1)
        AND (?2='' OR instr(c.path,rtrim(r.path,'/')||'/'||?2||'/')=1 OR instr(c.previous,rtrim(r.path,'/')||'/'||?2||'/')=1)
        AND c.id<?3 ORDER BY c.id DESC LIMIT ?4")
        .bind(q.root).bind(path).bind(q.before.unwrap_or(i64::MAX)).bind(q.limit.unwrap_or(100).clamp(1,500)).fetch_all(&s.db).await?;
    Ok(Json(json!({"roots":roots,"changes":changes})))
}

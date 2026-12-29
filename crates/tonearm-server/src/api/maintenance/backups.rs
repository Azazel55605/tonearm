use super::{ApiError, ApiResult, AppState, Deserialize, Json, Principal, Scope, State, Value};
use axum::{extract::Path, http::StatusCode};
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Schedule {
    enabled: bool,
    interval_hours: u32,
    retain: u32,
}

#[utoipa::path(get,path="/library/backups",tag="library",responses((status=200,body=Value)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    Ok(Json(
        s.backups
            .status()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?,
    ))
}

#[utoipa::path(put,path="/library/backups",tag="library",request_body=Schedule,responses((status=204)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn save(
    State(s): State<AppState>,
    p: Principal,
    Json(q): Json<Schedule>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    if !(1..=8760).contains(&q.interval_hours) || !(1..=365).contains(&q.retain) {
        return Err(ApiError::BadRequest(
            "Choose 1–8760 hours and retain 1–365 snapshots.".into(),
        ));
    }
    sqlx::query("UPDATE backup_schedule SET enabled=?,interval_hours=?,retain=?")
        .bind(q.enabled)
        .bind(q.interval_hours)
        .bind(q.retain)
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post,path="/library/backups",tag="library",responses((status=202),(status=409)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn create(State(s): State<AppState>, p: Principal) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    if !s
        .scanner
        .current
        .try_lock()
        .is_ok_and(|scan| scan.is_none())
    {
        return Err(ApiError::Conflict("Wait for the scan to finish.".into()));
    }
    if !s.backups.request() {
        return Err(ApiError::Conflict("A backup is already running.".into()));
    }
    Ok(StatusCode::ACCEPTED)
}

/// Validate and preview a local snapshot. Restoration requires the offline CLI.
#[utoipa::path(get,path="/library/backups/{id}/preview",tag="library",params(("id"=String,Path)),responses((status=200,body=Value)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn preview(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    Ok(Json(
        s.backups
            .preview(&id)
            .await
            .map_err(|e| ApiError::Unprocessable(e.to_string()))?,
    ))
}

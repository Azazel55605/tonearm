//! Starting and watching library scans.

use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;

use super::dto::{ScanJob, StartScan};
use crate::AppState;
use crate::auth::{Principal, Scope};
use crate::error::{ApiError, ApiResult, ErrorBody};
use crate::scanner::ScanProgress;

#[derive(sqlx::FromRow)]
struct JobRow {
    id: i64,
    status: String,
    full_rescan: i64,
    started_at: i64,
    finished_at: Option<i64>,
    files_found: i64,
    files_done: i64,
    added: i64,
    updated: i64,
    removed: i64,
    errors: i64,
    message: Option<String>,
}

impl From<JobRow> for ScanJob {
    fn from(r: JobRow) -> Self {
        Self {
            id: r.id,
            status: r.status,
            full_rescan: r.full_rescan != 0,
            started_at: r.started_at,
            finished_at: r.finished_at,
            files_found: r.files_found,
            files_done: r.files_done,
            added: r.added,
            updated: r.updated,
            removed: r.removed,
            errors: r.errors,
            message: r.message,
        }
    }
}

macro_rules! job_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, status, full_rescan, started_at, finished_at, files_found, files_done, ",
            "added, updated, removed, errors, message FROM scan_jobs ",
            $rest
        )
    };
}

/// Recent scans, newest first.
#[utoipa::path(get, path = "/scans", tag = "scans",
    responses((status = 200, body = Vec<ScanJob>)),
    security(("bearer" = ["scan"]), ("cookie" = [])))]
pub async fn list(State(state): State<AppState>, p: Principal) -> ApiResult<Json<Vec<ScanJob>>> {
    p.require(Scope::Scan)?;
    let rows: Vec<JobRow> = sqlx::query_as(job_select!("ORDER BY id DESC LIMIT 20"))
        .fetch_all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(ScanJob::from).collect()))
}

/// One scan.
#[utoipa::path(get, path = "/scans/{id}", tag = "scans", params(("id" = i64, Path)),
    responses((status = 200, body = ScanJob), (status = 404, body = ErrorBody)),
    security(("bearer" = ["scan"]), ("cookie" = [])))]
pub async fn get(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<ScanJob>> {
    p.require(Scope::Scan)?;
    let row: JobRow = sqlx::query_as(job_select!("WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("scan"))?;
    Ok(Json(row.into()))
}

/// Starts a scan of all library folders. Only new and changed files are read
/// unless `full` is set.
#[utoipa::path(post, path = "/scans", tag = "scans", request_body(content = StartScan, description = "Optional"),
    responses((status = 202, body = ScanJob), (status = 409, body = ErrorBody)),
    security(("bearer" = ["scan"]), ("cookie" = [])))]
pub async fn start(
    State(state): State<AppState>,
    p: Principal,
    body: Option<Json<StartScan>>,
) -> ApiResult<(StatusCode, Json<ScanJob>)> {
    p.require(Scope::Scan)?;
    let full = body.as_ref().is_some_and(|b| b.full);
    let scope = match body.map(|b| b.0) {
        Some(StartScan {
            root: Some(id),
            path,
            ..
        }) => {
            if sqlx::query_scalar::<_, i64>("SELECT 1 FROM library_roots WHERE id=?")
                .bind(id)
                .fetch_optional(&state.db)
                .await?
                .is_none()
            {
                return Err(ApiError::NotFound("library root"));
            }
            Some((
                id,
                super::folders::clean_relative(path.as_deref().unwrap_or_default())?,
            ))
        }
        Some(StartScan { path: Some(_), .. }) => {
            return Err(ApiError::BadRequest("Choose a root for the folder.".into()));
        }
        _ => None,
    };
    let id = state.scanner.start_in(full, Some(p.user_id), scope).await?;
    let row: JobRow = sqlx::query_as(job_select!("WHERE id = ?"))
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(row.into())))
}

/// Stops the running scan after the folder it is reading.
#[utoipa::path(post, path = "/scans/cancel", tag = "scans",
    responses((status = 202), (status = 409, body = ErrorBody)),
    security(("bearer" = ["scan"]), ("cookie" = [])))]
pub async fn cancel(State(state): State<AppState>, p: Principal) -> ApiResult<StatusCode> {
    p.require(Scope::Scan)?;
    if state.scanner.cancel().await {
        Ok(StatusCode::ACCEPTED)
    } else {
        Err(ApiError::Conflict("No scan is running.".into()))
    }
}

/// Live scan progress over a WebSocket. Each message is a JSON
/// `ScanProgress`; the latest scan's state is sent on connect.
#[utoipa::path(get, path = "/scans/events", tag = "scans",
    responses((status = 101, description = "WebSocket of ScanProgress messages", body = ScanProgress)),
    security(("bearer" = ["scan"]), ("cookie" = [])))]
pub async fn events(
    State(state): State<AppState>,
    p: Principal,
    ws: WebSocketUpgrade,
) -> ApiResult<Response> {
    p.require(Scope::Scan)?;
    let rx = state.scanner.subscribe();
    let latest: Option<JobRow> = sqlx::query_as(job_select!("ORDER BY id DESC LIMIT 1"))
        .fetch_optional(&state.db)
        .await?;
    let snapshot = latest.map(|r| ScanProgress {
        job_id: r.id,
        phase: if r.status == "running" {
            "reading"
        } else {
            "done"
        }
        .into(),
        status: r.status,
        files_found: r.files_found,
        files_to_read: r.files_found,
        files_done: r.files_done,
        added: r.added,
        updated: r.updated,
        removed: r.removed,
        errors: r.errors,
        message: r.message,
    });
    Ok(ws.on_upgrade(move |socket| forward(socket, rx, snapshot)))
}

async fn forward(
    mut socket: WebSocket,
    mut rx: tokio::sync::broadcast::Receiver<ScanProgress>,
    snapshot: Option<ScanProgress>,
) {
    let send = |p: &ScanProgress| serde_json::to_string(p).map(|s| Message::Text(s.into()));
    if let Some(s) = snapshot
        && let Ok(m) = send(&s)
        && socket.send(m).await.is_err()
    {
        return;
    }
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(p) => {
                    let Ok(m) = send(&p) else { continue };
                    if socket.send(m).await.is_err() { return; }
                }
                // Slow client: skip to the newest events.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            },
            msg = socket.recv() => match msg {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

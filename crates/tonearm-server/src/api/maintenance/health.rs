use super::{
    ApiError, ApiResult, AppState, Deserialize, IntoParams, Json, Principal, Query, Scope, State,
    Value, json,
};
use utoipa::ToSchema;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in=Query,rename_all="camelCase")]
pub(super) struct Filter {
    root: Option<i64>,
    path: Option<String>,
    exact_folder: Option<bool>,
    album: Option<i64>,
    severity: Option<String>,
    kind: Option<String>,
    search: Option<String>,
    dismissed: Option<bool>,
    group_by: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
}

#[derive(sqlx::FromRow)]
struct Row {
    findings: i64,
    total: i64,
    affected: i64,
    sample: sqlx::types::Json<Value>,
}

/// Get filtered evidence or a count and example per group.
#[utoipa::path(get,path="/library/health",tag="library",params(Filter),responses((status=200,body=Value)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn report(
    State(s): State<AppState>,
    p: Principal,
    Query(q): Query<Filter>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    let group = q.group_by.as_deref().unwrap_or("none");
    if !matches!(group, "none" | "album" | "folder" | "severity") {
        return Err(ApiError::BadRequest(
            "Group by folder, album or severity.".into(),
        ));
    }
    let path = crate::api::folders::clean_relative(q.path.as_deref().unwrap_or_default())?;
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or_default();
    let rows: Vec<Row> = sqlx::query_as(include_str!("health.sql"))
        .bind(q.root)
        .bind(path)
        .bind(q.album)
        .bind(q.severity)
        .bind(q.kind)
        .bind(q.search.unwrap_or_default())
        .bind(q.dismissed.unwrap_or(false))
        .bind(group)
        .bind(limit)
        .bind(offset)
        .bind(q.exact_folder.unwrap_or(false))
        .fetch_all(&s.db)
        .await?;
    let (total, affected) = rows.first().map_or((0, 0), |r| (r.total, r.affected));
    let items: Vec<_> = rows
        .into_iter()
        .map(|r| {
            let mut sample = r.sample.0;
            if group == "none" {
                return sample;
            }
            let key = match group {
                "album" => json!({"album":sample["albumId"].as_i64().unwrap_or(0)}),
                "folder" => {
                    json!({"root":sample["rootId"],"path":sample["folder"],"exactFolder":true})
                }
                _ => json!({"severity":sample["severity"]}),
            };
            if let Some(obj) = sample.as_object_mut() {
                obj.remove("id");
            }
            json!({"filter":key,"count":r.findings,"example":sample})
        })
        .collect();
    let last: Option<i64> =
        sqlx::query_scalar("SELECT max(finished_at) FROM scan_jobs WHERE status='completed'")
            .fetch_one(&s.db)
            .await?;
    Ok(Json(
        json!({"items":items,"total":total,"findings":affected,"groupBy":group,"lastScanAt":last,"offset":offset,"limit":limit}),
    ))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct Dismiss {
    id: String,
    dismissed: bool,
}

/// Dismiss this evidence only. A changed diagnosis is shown again.
#[utoipa::path(put,path="/library/health/dismiss",tag="library",request_body=Dismiss,responses((status=204)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn dismiss(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<Dismiss>,
) -> ApiResult<axum::http::StatusCode> {
    p.require(Scope::Admin)?;
    if body.id.len() > 32768
        || serde_json::from_str::<(String, Option<i64>, String, String, Option<String>)>(&body.id)
            .is_err()
    {
        return Err(ApiError::BadRequest("Choose a finding.".into()));
    }
    let query = if body.dismissed {
        "INSERT OR REPLACE INTO health_dismissals(id,at) VALUES(?,unixepoch())"
    } else {
        "DELETE FROM health_dismissals WHERE id=?"
    };
    sqlx::query(query).bind(body.id).execute(&s.db).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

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

// A finding identifies a track except for an unreadable file or unavailable
// root. Resolve the file path, parent album and dismissal ID when needed.
macro_rules! health_report {
    ($source:literal, $page:literal) => {
        concat!(
            include_str!("health.sql"),
            ", hits AS (", $source, "), ",
            include_str!("health_locations.sql"),
            ", page AS (", $page, ")
            SELECT findings,total,affected,
                json_object('id',identity,'rootId',root_id,'path',path,'folder',rtrim(folder,'/'),'scannedAt',scanned_at,
                    'trackId',track,'albumId',album,'album',album_title,'kind',kind,'severity',severity,
                    'uncertain',json(iif(uncertain,'true','false')),'evidence',detail,'relatedPath',related) AS sample
            FROM page"
        )
    };
}

// The overview only needs one example for each severity. Aggregate first
// so large groups don't read a path and construct a JSON ID for every track.
const OVERVIEW: &str = health_report!(
    "SELECT *, count(*) findings FROM matched GROUP BY severity",
    "SELECT *,count(*) OVER() total,sum(findings) OVER() affected FROM locations
     ORDER BY priority LIMIT ?9 OFFSET ?10"
);

const GROUPS: &str = health_report!(
    "SELECT * FROM matched",
    "SELECT *,CASE ?8 WHEN 'folder' THEN json_array(root_id,rtrim(folder,'/')) WHEN 'album' THEN album
           ELSE severity END AS bucket,
           count(*) AS findings,count(*) OVER() AS total,sum(count(*)) OVER() AS affected
     FROM filtered GROUP BY bucket
     ORDER BY min(priority),findings DESC,bucket LIMIT ?9 OFFSET ?10"
);

// Each ungrouped finding has a distinct identity. No aggregate or full
// GROUP BY sort is needed before taking the requested page.
const FINDINGS: &str = health_report!(
    "SELECT * FROM matched",
    "SELECT *,1 findings, count(*) OVER() AS total,count(*) OVER() AS affected
     FROM filtered ORDER BY priority,identity LIMIT ?9 OFFSET ?10"
);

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
    let mut tx = s.db.begin().await?;
    let overview = group == "severity"
        && q.root.is_none()
        && path.is_empty()
        && !q.exact_folder.unwrap_or(false)
        && q.album.is_none()
        && q.search.as_deref().is_none_or(str::is_empty)
        && !q.dismissed.unwrap_or(false)
        && !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM health_dismissals)")
            .fetch_one(&mut *tx)
            .await?;
    let query = if overview {
        OVERVIEW
    } else if group == "none" {
        FINDINGS
    } else {
        GROUPS
    };
    let rows: Vec<Row> = sqlx::query_as(query)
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
        .fetch_all(&mut *tx)
        .await?;
    let last: Option<i64> =
        sqlx::query_scalar("SELECT max(finished_at) FROM scan_jobs WHERE status='completed'")
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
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

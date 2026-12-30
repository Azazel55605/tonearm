//! Compact rankings for the native offline planner. The account's preferences,
//! budget, pinned items and storage information stay on the device.
use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite};
use utoipa::{IntoParams, ToSchema};

use crate::{
    AppState,
    auth::{Principal, Scope},
    error::ApiResult,
};

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
enum Source {
    Recent,
    Favourites,
    Frequent,
}

#[derive(Deserialize, IntoParams)]
pub struct Ranking {
    source: Source,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    id: i64,
    file_size: i64,
    duration_ms: i64,
    start_ms: i64,
    end_ms: Option<i64>,
}

/// Up to 5,000 eligible local files in selection order. Retrieve full metadata
/// only for the chosen IDs through the existing queue track endpoint.
#[utoipa::path(get, path = "/library/download-candidates", tag = "library", params(Ranking),
    responses((status = 200, body = Vec<Candidate>)), security(("bearer" = ["read","stream"]), ("cookie" = [])))]
pub async fn candidates(
    State(s): State<AppState>,
    p: Principal,
    Query(q): Query<Ranking>,
) -> ApiResult<Json<Vec<Candidate>>> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    let mut sql = QueryBuilder::<Sqlite>::new(
        "SELECT t.id, f.size AS file_size, t.duration_ms, t.start_ms, t.end_ms
         FROM tracks t JOIN files f ON f.id=t.file_id ",
    );
    let order = match q.source {
        Source::Recent => "t.created_at DESC, t.id DESC",
        Source::Favourites => {
            sql.push("JOIN favourites a ON a.item_id=t.id AND a.kind='track' AND a.user_id=")
                .push_bind(p.user_id);
            "a.added_at DESC, t.id DESC"
        }
        Source::Frequent => {
            sql.push(
                "JOIN (SELECT track_id, count(*) AS n, max(started_at) AS latest FROM plays
                WHERE counted=1 AND started_at >= (unixepoch()-90*86400)*1000 AND user_id=",
            )
            .push_bind(p.user_id)
            .push(" GROUP BY track_id) a ON a.track_id=t.id");
            "a.n DESC, a.latest DESC, t.id"
        }
    };
    sql.push(" WHERE f.size>0 AND f.error IS NULL AND t.id NOT IN (SELECT id FROM discovery_exclusions) ORDER BY ")
        .push(order)
        .push(" LIMIT 5000");
    Ok(Json(sql.build_query_as().fetch_all(&s.db).await?))
}

//! Recompute from the requester's recorded history in a single read snapshot.
//! No recap table, external service, or permanent copy of cleared history.
use axum::{
    Json,
    extract::{Query, State},
    http::header,
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::IntoParams;

use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};

#[derive(Debug, Deserialize, IntoParams)]
pub struct Year {
    /// Calendar year in UTC. Defaults to the most recent year with recorded plays.
    year: Option<i64>,
}

/// Annual listening recap. Includes plays whose original file has since disappeared.
#[utoipa::path(get, path="/recap", tag="listening", params(Year),
    responses((status=200,description="Available years, totals, monthly listening, and top five artists, tracks and albums")),
    security(("bearer"=["read"]), ("cookie"=[])))]
pub async fn annual(
    State(state): State<AppState>,
    p: Principal,
    Query(query): Query<Year>,
) -> ApiResult<impl IntoResponse> {
    p.require(Scope::Read)?;
    if query.year.is_some_and(|y| !(1..=9998).contains(&y)) {
        return Err(ApiError::BadRequest("Choose a calendar year.".into()));
    }
    let mut tx = state.db.begin().await?;
    let years: Vec<i64> = sqlx::query_scalar(
        "SELECT DISTINCT CAST(strftime('%Y', started_at/1000.0, 'unixepoch') AS INTEGER) AS year
         FROM plays WHERE user_id=? AND counted=1 AND year BETWEEN 1 AND 9998 ORDER BY year DESC",
    )
    .bind(p.user_id)
    .fetch_all(&mut *tx)
    .await?;
    let year = query.year.or_else(|| years.first().copied());
    let reply = if let Some(year) = year {
        let start = format!("{year:04}-01-01");
        let end = format!("{:04}-01-01", year + 1);
        let monthly: Vec<(i64,i64,i64,i64)> = sqlx::query_as(
            "SELECT CAST(strftime('%m',started_at/1000.0,'unixepoch') AS INTEGER),
                    count(*),sum(played_ms),count(DISTINCT date(started_at/1000.0,'unixepoch'))
             FROM plays WHERE user_id=? AND counted=1 AND started_at>=unixepoch(?)*1000 AND started_at<unixepoch(?)*1000
             GROUP BY 1 ORDER BY 1")
            .bind(p.user_id).bind(&start).bind(&end).fetch_all(&mut *tx).await?;
        let (mut plays, mut listened_ms, mut days) = (0_i64, 0_i64, 0_i64);
        let mut months = [0_i64; 12];
        for (m, n, ms, d) in monthly {
            plays += n;
            listened_ms = listened_ms.saturating_add(ms);
            days += d;
            if let Ok(index) = usize::try_from(m - 1)
                && let Some(slot) = months.get_mut(index)
            {
                *slot = ms;
            }
        }

        let mut reply = json!({"year":year, "years":years,"plays":plays,"listenedMs":listened_ms,"days":days,"months":months});
        for category in ["tracks", "albums", "artists"] {
            // Group by recording identity for tracks, and by album + artist for
            // releases. SQLite's single max() picks the latest recorded labels.
            let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(
                "SELECT CASE ?1 WHEN 'tracks' THEN p.title WHEN 'albums' THEN p.album ELSE p.artist END AS label,
                        coalesce(aa.name, p.artist) AS byline, count(*) AS n, max(p.started_at) AS recent
                 FROM plays p
                 LEFT JOIN tracks t ON ?1='albums' AND t.id=p.track_id
                 LEFT JOIN albums al ON al.id=t.album_id
                 LEFT JOIN artists aa ON aa.id=al.artist_id
                 WHERE p.user_id=?2 AND p.counted=1 AND p.started_at>=unixepoch(?3)*1000
                   AND p.started_at<unixepoch(?4)*1000 AND trim(label)<>''
                 GROUP BY CASE ?1
                   WHEN 'tracks' THEN coalesce(nullif(p.track_key,''),json_array(p.title,p.artist,p.album))
                   WHEN 'albums' THEN coalesce(al.id,json_array(p.album,p.artist))
                   ELSE p.artist END
                 ORDER BY n DESC, recent DESC, label, byline LIMIT 5",
            )
            .bind(category)
            .bind(p.user_id)
            .bind(&start)
            .bind(&end)
            .fetch_all(&mut *tx)
            .await?;
            reply[category] = rows
                .into_iter()
                .map(|(name, artist, n, _)| json!({"name":name,"artist":artist,"plays":n}))
                .collect::<Vec<Value>>()
                .into();
        }
        reply
    } else {
        json!({"year":null,"years":[]})
    };
    tx.commit().await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(reply)))
}

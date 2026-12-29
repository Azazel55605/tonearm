//! Claim the occurrence in SQLite before sending it. A restart can miss an
//! alarm but cannot ring it twice or play it hours late on reconnect.
use super::{Hub, access, unavailable};
use crate::{
    AppState,
    auth::Principal,
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tonearm_cast::{
    Repeat,
    connect::{Action, Queue, Request, Schedule, valid_tracks},
};
use tonearm_listening::now_ms;
use utoipa::ToSchema;

const DAY: i64 = 86_400_000;
const GRACE: i64 = 30_000;

#[derive(Debug, Serialize, sqlx::FromRow, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Alarm {
    id: i64,
    name: String,
    player: String,
    output: String,
    at_ms: Option<i64>,
    daily: bool,
    result: Option<String>,
}

pub(super) async fn list(db: &SqlitePool, user: i64) -> ApiResult<Vec<Alarm>> {
    Ok(sqlx::query_as(
        "SELECT id, name, player_name AS player, output_name AS output, next_at AS at_ms, daily, result
         FROM connect_schedules WHERE user_id=? ORDER BY next_at IS NULL, next_at, id",
    ).bind(user).fetch_all(db).await?)
}

#[utoipa::path(post,path="/connect/schedules",tag="connect",request_body=Schedule,responses((status=201,body=Object)),security(("bearer"=[])))]
pub async fn schedule(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<Schedule>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    access(&p)?;
    let now = now_ms();
    if !(now + 1..=now + 366 * DAY).contains(&body.at_ms)
        || !valid_tracks(&body.ids)
        || body.name.trim().is_empty()
        || body.name.len() > 512
    {
        return Err(ApiError::BadRequest(
            "Choose server music and a time in the next year.".into(),
        ));
    }
    // Sharing authorises live control only. Alarms must belong to the player's owner.
    let (player, output) = {
        let players = s.connect.lock();
        let v = players
            .get(&body.player)
            .filter(|v| v.owner == p.user_id && v.visible(p.user_id))
            .ok_or_else(unavailable)?;
        let d = v
            .snapshot
            .connect
            .as_ref()
            .and_then(|d| {
                d.outputs
                    .iter()
                    .find(|o| o.id == body.output && o.id != "silent")
            })
            .ok_or_else(|| ApiError::BadRequest("Choose an available output.".into()))?;
        (v.name.clone(), d.name.clone())
    };
    let id:Option<i64> = sqlx::query_scalar(
        "INSERT INTO connect_schedules(user_id,player,player_name,output,output_name,name,tracks,next_at,daily)
         SELECT ?,?,?,?,?,?,?,?,? WHERE (SELECT COUNT(*) FROM connect_schedules WHERE user_id=?)<100
         RETURNING id",
    )
        .bind(p.user_id)
        .bind(body.player)
        .bind(player)
        .bind(body.output)
        .bind(output)
        .bind(body.name)
        .bind(sqlx::types::Json(body.ids))
        .bind(body.at_ms)
        .bind(body.daily)
        .bind(p.user_id)
        .fetch_optional(&s.db).await?;
    let id = id.ok_or_else(|| ApiError::Conflict("Remove an old alarm first.".into()))?;
    Ok((StatusCode::CREATED, Json(json!({"id":id}))))
}

#[utoipa::path(delete,path="/connect/schedules/{id}",tag="connect",params(("id"=i64,Path)),responses((status=204)),security(("bearer"=[])))]
pub async fn cancel(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    access(&p)?;
    sqlx::query("DELETE FROM connect_schedules WHERE user_id=? AND id=?")
        .bind(p.user_id)
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn next(at: i64, now: i64, daily: bool) -> Option<i64> {
    daily.then(|| at + ((now - at) / DAY + 1) * DAY)
}

async fn due(db: &SqlitePool, hub: &Arc<Hub>, now: i64) -> sqlx::Result<()> {
    let rows = sqlx::query(
        "SELECT id,user_id,player,output,tracks,next_at,daily FROM connect_schedules
         WHERE next_at<=? ORDER BY next_at LIMIT 100",
    )
    .bind(now)
    .fetch_all(db)
    .await?;
    for row in rows {
        let id: i64 = row.try_get("id")?;
        let at: i64 = row.try_get("next_at")?;
        let following = next(at, now, row.try_get("daily")?);
        let late = now - at > GRACE;
        let result = if late {
            "Missed · server offline"
        } else {
            "Starting…"
        };
        if sqlx::query("UPDATE connect_schedules SET next_at=?,result=? WHERE id=? AND next_at=?")
            .bind(following)
            .bind(result)
            .bind(id)
            .bind(at)
            .execute(db)
            .await?
            .rows_affected()
            == 0
            || late
        {
            continue;
        }
        let owner: i64 = row.try_get("user_id")?;
        let player: String = row.try_get("player")?;
        let output: String = row.try_get("output")?;
        let tracks: sqlx::types::Json<Vec<i64>> = row.try_get("tracks")?;
        let queue = Queue {
            continuation: None,
            ids: tracks.0,
            index: 0,
            position_ms: 0,
            shuffle: false,
            repeat: Repeat::Off,
        };
        let request = Request {
            revision: None,
            session_id: None,
            action: Action::Transfer {
                queue,
                play: true,
                output: Some(output),
            },
        };
        let hub = hub.clone();
        let db = db.clone();
        tokio::spawn(async move {
            let result = match hub.dispatch(owner, &player, request).await {
                Ok(_) => "Played".to_owned(),
                Err(ApiError::NotFound(_)) => "Missed · player offline".into(),
                Err(e) => format!("Missed · {e}"),
            };
            if let Err(e) = sqlx::query("UPDATE connect_schedules SET result=? WHERE id=?")
                .bind(result)
                .bind(id)
                .execute(&db)
                .await
            {
                tracing::warn!(%e,"could not save alarm result");
            }
        });
    }
    Ok(())
}

pub async fn run_schedules(db: SqlitePool, hub: Weak<Hub>) {
    // A previous process may have been interrupted between claiming and
    // acknowledging a start. Its outcome is unknown, so don't try it again.
    if let Err(e) = sqlx::query(
        "UPDATE connect_schedules SET result='Interrupted · check player' WHERE result='Starting…'",
    )
    .execute(&db)
    .await
    {
        tracing::warn!(%e,"could not recover alarm results");
    }
    while let Some(active) = hub.upgrade() {
        if let Err(e) = due(&db, &active, now_ms()).await {
            tracing::warn!(%e,"could not read playback schedules");
        }
        drop(active);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn one_shot_and_overdue_daily_alarms() {
        assert_eq!(super::next(100, 101, false), None);
        assert_eq!(super::next(100, 100, true), Some(100 + super::DAY));
        assert_eq!(
            super::next(100, 201 + super::DAY * 5, true),
            Some(100 + super::DAY * 6)
        );
    }
}

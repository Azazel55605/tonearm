//! Groups are explicit catalog links. Suggestions never hide or merge an album.
use super::{
    ApiError, ApiResult, AppState, Deserialize, IntoParams, Json, Principal, Query, Scope, State,
    Value, json,
};
use axum::{extract::Path, http::StatusCode};
use sqlx::types::Json as DbJson;
use std::collections::HashSet;
use utoipa::ToSchema;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub(super) struct Browse {
    album: Option<i64>,
    offset: Option<u32>,
    limit: Option<u32>,
}

/// Groups and proposed pairs sharing a release group or artist/title.
#[utoipa::path(get,path="/library/editions",tag="library",params(Browse),responses((status=200,body=Value)),security(("bearer"=["read"]),("cookie"=[])))]
pub(super) async fn list(
    State(s): State<AppState>,
    p: Principal,
    Query(q): Query<Browse>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Read)?;
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let offset = q.offset.unwrap_or_default();
    let groups:Vec<DbJson<Value>>=sqlx::query_scalar(
        "SELECT json_object('id',g.id,'name',g.name,'preferredAlbumId',g.preferred,'albumIds',json_group_array(m.album_id ORDER BY m.album_id))
        FROM edition_groups g JOIN edition_members m ON m.group_id=g.id
        WHERE ?1 IS NULL OR g.id=(SELECT group_id FROM edition_members WHERE album_id=?1)
        GROUP BY g.id ORDER BY g.name,g.id LIMIT ?2 OFFSET ?3")
        .bind(q.album).bind(limit).bind(offset).fetch_all(&s.db).await?;
    let suggestions:Vec<DbJson<Value>>=sqlx::query_scalar(
        "WITH pairs AS (
        SELECT a.id l,b.id r,0 mb FROM albums a JOIN albums b ON a.artist_id=b.artist_id AND a.title=b.title AND a.id<b.id
        UNION ALL SELECT a.album_id,b.album_id,1 FROM album_matches a JOIN album_matches b ON a.group_id=b.group_id
            AND a.album_id<b.album_id WHERE length(a.group_id)=36
        )
        SELECT json_object('albumIds',json_array(l,r),'reason',iif(max(mb),'releaseGroup','artistTitle'))
        FROM pairs WHERE (?1 IS NULL OR ?1 IN(l,r)) AND NOT EXISTS(
         SELECT 1 FROM edition_members x JOIN edition_members y USING(group_id) WHERE x.album_id=l AND y.album_id=r)
        GROUP BY l,r ORDER BY l,r LIMIT ?2 OFFSET ?3")
        .bind(q.album).bind(limit).bind(offset).fetch_all(&s.db).await?;
    Ok(Json(json!({"groups":groups,"suggestions":suggestions})))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Group {
    id: Option<i64>,
    name: String,
    album_ids: Vec<i64>,
    preferred_album_id: i64,
}

/// Create or replace a group. Existing groups never lose members implicitly.
#[utoipa::path(put,path="/library/editions",tag="library",request_body=Group,responses((status=200,body=Value)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn save(
    State(s): State<AppState>,
    p: Principal,
    Json(g): Json<Group>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    let ids: HashSet<_> = g.album_ids.iter().copied().collect();
    let name = g.name.trim();
    if name.is_empty()
        || name.chars().count() > 200
        || !(2..=100).contains(&ids.len())
        || ids.len() != g.album_ids.len()
        || !ids.contains(&g.preferred_album_id)
    {
        return Err(ApiError::BadRequest(
            "Name the group and pick a preferred edition from 2–100 different albums.".into(),
        ));
    }
    let mut tx = s.db.begin_with("BEGIN IMMEDIATE").await?;
    let valid: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM albums WHERE id IN (SELECT value FROM json_each(?))",
    )
    .bind(DbJson(&g.album_ids))
    .fetch_one(&mut *tx)
    .await?;
    if valid.unsigned_abs() != ids.len() as u64 {
        return Err(ApiError::NotFound("album"));
    }
    let id = if let Some(id) = g.id {
        if sqlx::query("UPDATE edition_groups SET name=?,preferred=? WHERE id=?")
            .bind(name)
            .bind(g.preferred_album_id)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 0
        {
            return Err(ApiError::NotFound("group"));
        }
        sqlx::query("DELETE FROM edition_members WHERE group_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        id
    } else {
        sqlx::query_scalar("INSERT INTO edition_groups(name,preferred) VALUES(?,?) RETURNING id")
            .bind(name)
            .bind(g.preferred_album_id)
            .fetch_one(&mut *tx)
            .await?
    };
    sqlx::query("INSERT INTO edition_members(album_id,group_id) SELECT value,? FROM json_each(?)")
        .bind(id)
        .bind(DbJson(g.album_ids))
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            if e.as_database_error()
                .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
            {
                ApiError::Conflict("An album already belongs to another group.".into())
            } else {
                e.into()
            }
        })?;
    tx.commit().await?;
    Ok(Json(json!({"id":id})))
}

#[utoipa::path(delete,path="/library/editions/{id}",tag="library",params(("id"=i64,Path)),responses((status=204)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn remove(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    if sqlx::query("DELETE FROM edition_groups WHERE id=?")
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::NotFound("group"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Compare {
    album_ids: Vec<i64>,
}

/// Compare editions without sharing paths or file hashes with regular listeners.
#[utoipa::path(post,path="/library/editions/compare",tag="library",request_body=Compare,responses((status=200,body=Value)),security(("bearer"=["read"]),("cookie"=[])))]
pub(super) async fn compare(
    State(s): State<AppState>,
    p: Principal,
    Json(q): Json<Compare>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Read)?;
    if !(2..=12).contains(&q.album_ids.len())
        || q.album_ids.iter().collect::<HashSet<_>>().len() != q.album_ids.len()
    {
        return Err(ApiError::BadRequest("Choose 2–12 different albums.".into()));
    }
    let rows: Vec<DbJson<Value>> = sqlx::query_scalar(include_str!("editions.sql"))
        .bind(DbJson(&q.album_ids))
        .fetch_all(&s.db)
        .await?;
    if rows.len() != q.album_ids.len() {
        return Err(ApiError::NotFound("album"));
    }
    Ok(Json(json!({"albums":rows})))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Split {
    album_id: i64,
    track_ids: Vec<i64>,
}

/// Untagged editions can share one catalog album. Explicitly separate selected
/// tracks, keeping the track IDs and all audio bytes untouched.
#[utoipa::path(post,path="/library/editions/split",tag="library",request_body=Split,responses((status=200,body=Value)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn split(
    State(s): State<AppState>,
    p: Principal,
    Json(q): Json<Split>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    let guard = s.scanner.current.lock().await;
    if guard.is_some() {
        return Err(ApiError::Conflict("Wait for the scan to finish.".into()));
    }
    let mut tx = s.db.begin_with("BEGIN IMMEDIATE").await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM tracks WHERE album_id=?")
        .bind(q.album_id)
        .fetch_one(&mut *tx)
        .await?;
    if q.track_ids.is_empty() || q.track_ids.len() as u64 >= count.unsigned_abs() {
        return Err(ApiError::BadRequest(
            "Choose a subset of the album's tracks.".into(),
        ));
    }
    let id:i64=sqlx::query_scalar("INSERT INTO albums(title,artist_id,release_key,year,genre,artwork_id,folder,created_at)
        SELECT title,artist_id,'manual:'||lower(hex(randomblob(16))),year,genre,artwork_id,
        coalesce((SELECT rtrim(f.dir,'/') FROM files f JOIN tracks t ON f.id=t.file_id WHERE t.id=?),folder),unixepoch()
        FROM albums WHERE id=? AND release_key='' RETURNING id")
        .bind(q.track_ids[0]).bind(q.album_id).fetch_optional(&mut *tx).await?
        .ok_or_else(||ApiError::Conflict("Only an album without a release ID can be split.".into()))?;
    let moved = sqlx::query(
        "UPDATE tracks SET album_id=? WHERE album_id=? AND id IN(SELECT value FROM json_each(?))",
    )
    .bind(id)
    .bind(q.album_id)
    .bind(DbJson(&q.track_ids))
    .execute(&mut *tx)
    .await?;
    if moved.rows_affected() != q.track_ids.len() as u64 {
        return Err(ApiError::Conflict(
            "The album or track selection changed.".into(),
        ));
    }
    tx.commit().await?;
    Ok(Json(json!({"albumId":id})))
}

/// Undo a manual split. Never discard an independent album preference.
#[utoipa::path(delete,path="/library/editions/split/{id}",tag="library",params(("id"=i64,Path)),responses((status=204)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn undo_split(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    let guard = s.scanner.current.lock().await;
    if guard.is_some() {
        return Err(ApiError::Conflict("Wait for the scan to finish.".into()));
    }
    let mut tx = s.db.begin_with("BEGIN IMMEDIATE").await?;
    let original:i64=sqlx::query_scalar("SELECT a.id FROM albums b JOIN albums a ON a.artist_id=b.artist_id AND a.title=b.title
        WHERE b.id=?1 AND b.release_key LIKE 'manual:%' AND a.release_key=''
        AND NOT EXISTS(SELECT 1 FROM favourites WHERE kind='album' AND item_id=?1)
        AND NOT EXISTS(SELECT 1 FROM edition_members WHERE album_id=?1)
        AND NOT EXISTS(SELECT 1 FROM radio_stations WHERE station->>'$.seed.kind'='album' AND station->>'$.seed.id'=?1)")
        .bind(id).fetch_optional(&mut *tx).await?.ok_or_else(||ApiError::Conflict("The original must exist and the split edition must be outside groups, favourites and saved stations.".into()))?;
    sqlx::query("UPDATE tracks SET album_id=? WHERE album_id=?")
        .bind(original)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM albums WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

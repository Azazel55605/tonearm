//! Sharing by exact username, without exposing the account directory.
use super::{ApiError, ApiResult, AppState, Json, Path, Principal, Scope, State, StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use utoipa::ToSchema;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Viewer,
    Editor,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct Invite {
    username: String,
    role: Permission,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    user_id: i64,
    username: String,
    name: String,
    role: String,
}

async fn owner(db: &mut SqliteConnection, id: &str, user: i64) -> ApiResult<()> {
    sqlx::query_scalar::<_, String>("SELECT id FROM playlists WHERE id=? AND user_id=?")
        .bind(id)
        .bind(user)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("playlist"))?;
    Ok(())
}

async fn members(db: &mut SqliteConnection, id: &str) -> ApiResult<Vec<Member>> {
    Ok(sqlx::query_as(
        "SELECT a.user_id,u.username,coalesce(nullif(u.display_name,''),u.username) AS name,a.role
        FROM playlist_access a JOIN users u ON a.user_id=u.id WHERE a.playlist_id=?
        ORDER BY a.role='owner' DESC,name COLLATE NOCASE,a.user_id",
    )
    .bind(id)
    .fetch_all(db)
    .await?)
}

#[utoipa::path(get,path="/playlists/{id}/members",tag="playlists",params(("id"=String,Path)),
    responses((status=200,body=Vec<Member>)),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn list(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Member>>> {
    p.require(Scope::Read)?;
    let mut tx = s.db.begin().await?;
    owner(&mut tx, &id, p.user_id).await?;
    let result = members(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[utoipa::path(put,path="/playlists/{id}/members",tag="playlists",params(("id"=String,Path)),request_body=Invite,
    responses((status=200,body=Vec<Member>)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn share(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(body): Json<Invite>,
) -> ApiResult<Json<Vec<Member>>> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    let mut tx = s.db.begin_with("BEGIN IMMEDIATE").await?;
    owner(&mut tx, &id, p.user_id).await?;
    let username = crate::auth::check_username(&body.username)?;
    let user: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username=?")
        .bind(username)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound("account"))?;
    if user == p.user_id {
        return Err(ApiError::Unprocessable(
            "You already own this playlist.".into(),
        ));
    }
    let role = match body.role {
        Permission::Viewer => "viewer",
        Permission::Editor => "editor",
    };
    let changed = sqlx::query(
        "INSERT INTO playlist_members(playlist_id,user_id,role) VALUES(?,?,?)
         ON CONFLICT(playlist_id,user_id) DO UPDATE SET role=excluded.role WHERE role<>excluded.role",
    )
    .bind(&id)
    .bind(user)
    .bind(role)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed > 0 {
        touch(&mut tx, &id, p.user_id).await?;
    }
    let result = members(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn touch(db: &mut SqliteConnection, id: &str, author: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE playlists SET updated_at=max(updated_at+1,CAST(unixepoch('subsec')*1000 AS INTEGER)) WHERE id=?")
        .bind(id).execute(&mut *db).await?;
    tonearm_playlists::record_version(db, id, author, "sharing").await
}

/// The owner can remove a collaborator. A collaborator can leave.
#[utoipa::path(delete,path="/playlists/{id}/members/{user}",tag="playlists",params(("id"=String,Path),("user"=i64,Path)),
    responses((status=204)),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn remove(
    State(s): State<AppState>,
    p: Principal,
    Path((id, user)): Path<(String, i64)>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    let mut tx = s.db.begin_with("BEGIN IMMEDIATE").await?;
    if user != p.user_id {
        owner(&mut tx, &id, p.user_id).await?;
    }
    if sqlx::query("DELETE FROM playlist_members WHERE playlist_id=? AND user_id=?")
        .bind(&id)
        .bind(user)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::NotFound("playlist member"));
    }
    touch(&mut tx, &id, p.user_id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

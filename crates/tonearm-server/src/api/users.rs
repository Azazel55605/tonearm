//! User management (admins only).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;

use super::auth::load_user;
use super::dto::{NewUser, User, UserUpdate};
use crate::AppState;
use crate::auth::{
    Principal, Role, Scope, check_new_password, check_username, hash_password_async,
};
use crate::db::now;
use crate::error::{ApiError, ApiResult, ErrorBody};

async fn admin_count(state: &AppState) -> ApiResult<i64> {
    Ok(
        sqlx::query_scalar!("SELECT COUNT(*) FROM users WHERE role = 'admin'")
            .fetch_one(&state.db)
            .await?,
    )
}

/// All accounts.
#[utoipa::path(get, path = "/users", tag = "users",
    responses((status = 200, body = Vec<User>), (status = 403, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn list(State(state): State<AppState>, p: Principal) -> ApiResult<Json<Vec<User>>> {
    p.require(Scope::Admin)?;
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", username, role, created_at FROM users ORDER BY username"#
    )
    .fetch_all(&state.db)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(User {
                id: r.id,
                username: r.username,
                role: Role::parse(&r.role)?,
                created_at: r.created_at,
            })
        })
        .collect::<ApiResult<Vec<_>>>()
        .map(Json)
}

/// Creates an account.
#[utoipa::path(post, path = "/users", tag = "users", request_body = NewUser,
    responses((status = 201, body = User), (status = 409, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn create(
    State(state): State<AppState>,
    p: Principal,
    Json(body): Json<NewUser>,
) -> ApiResult<(StatusCode, Json<User>)> {
    p.require(Scope::Admin)?;
    let username = check_username(&body.username)?;
    check_new_password(&body.password)?;
    let hash = hash_password_async(body.password).await?;
    let role = body.role.as_str();
    let now = now();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO users (username, password_hash, role, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?) ON CONFLICT (username) DO NOTHING RETURNING id AS "id!""#,
        username,
        hash,
        role,
        now,
        now
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::Conflict(format!("The username {username} is taken.")))?;
    Ok((StatusCode::CREATED, Json(load_user(&state, id).await?)))
}

/// Changes an account's role or password.
#[utoipa::path(patch, path = "/users/{id}", tag = "users", request_body = UserUpdate,
    params(("id" = i64, Path)),
    responses((status = 200, body = User), (status = 404, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn update(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(body): Json<UserUpdate>,
) -> ApiResult<Json<User>> {
    p.require(Scope::Admin)?;
    let user = load_user(&state, id).await?;
    let now = now();
    if let Some(role) = body.role
        && role != user.role
    {
        if user.role == Role::Admin && admin_count(&state).await? <= 1 {
            return Err(ApiError::Conflict(
                "This is the only admin. Make someone else an admin first.".into(),
            ));
        }
        let r = role.as_str();
        sqlx::query!(
            "UPDATE users SET role = ?, updated_at = ? WHERE id = ?",
            r,
            now,
            id
        )
        .execute(&state.db)
        .await?;
    }
    if let Some(pw) = body.password {
        check_new_password(&pw)?;
        let hash = hash_password_async(pw).await?;
        let mut tx = state.db.begin().await?;
        sqlx::query!(
            "UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?",
            hash,
            now,
            id
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!("DELETE FROM sessions WHERE user_id = ?", id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(Json(load_user(&state, id).await?))
}

/// Deletes an account, its sessions and its API tokens.
#[utoipa::path(delete, path = "/users/{id}", tag = "users",
    params(("id" = i64, Path)),
    responses((status = 204), (status = 409, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn delete(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    if id == p.user_id {
        return Err(ApiError::Conflict(
            "You can't delete your own account.".into(),
        ));
    }
    let user = load_user(&state, id).await?;
    if user.role == Role::Admin && admin_count(&state).await? <= 1 {
        return Err(ApiError::Conflict(
            "You can't delete the only admin.".into(),
        ));
    }
    sqlx::query!("DELETE FROM users WHERE id = ?", id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

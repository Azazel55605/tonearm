//! First-run setup, login, sessions and personal API tokens.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header::{SET_COOKIE, USER_AGENT};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

use super::dto::{
    ApiToken, CreatedApiToken, Credentials, LoginResponse, Me, NewApiToken, PasswordChange,
    ProfileUpdate, SetupStatus, User,
};
use crate::AppState;
use crate::auth::{
    self, Principal, Role, SESSION_COOKIE, Scope, check_new_password, check_username,
    hash_password_async, verify_password_async,
};
use crate::db::now;
use crate::error::{ApiError, ApiResult, ErrorBody};

fn session_cookie(token: &str, max_age_secs: i64) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age_secs}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static(""))
}

pub(crate) async fn load_user(state: &AppState, id: i64) -> ApiResult<User> {
    let r = sqlx::query!(
        r#"SELECT id AS "id!", username, display_name, role, created_at FROM users WHERE id = ?"#,
        id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("user"))?;
    Ok(User {
        id: r.id,
        username: r.username,
        display_name: r.display_name,
        role: Role::parse(&r.role)?,
        created_at: r.created_at,
    })
}

async fn me_for(state: &AppState, p: &Principal) -> ApiResult<Me> {
    Ok(Me {
        user: load_user(state, p.user_id).await?,
        scopes: p.scopes.clone(),
    })
}

async fn login_response(
    state: &AppState,
    user_id: i64,
    headers: &HeaderMap,
    status: StatusCode,
) -> ApiResult<Response> {
    let ua = headers
        .get(USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(200).collect());
    let token = auth::create_session(state, user_id, ua).await?;
    let p = auth::authenticate(state, &token)
        .await?
        .ok_or_else(|| ApiError::Internal("new session not found".into()))?;
    let user = me_for(state, &p).await?;
    let max_age = i64::from(state.settings.config.auth.session_days) * 86_400;
    let mut res = (
        status,
        Json(LoginResponse {
            token: token.clone(),
            user,
        }),
    )
        .into_response();
    res.headers_mut()
        .insert(SET_COOKIE, session_cookie(&token, max_age));
    Ok(res)
}

/// Whether the server still needs its first admin account.
#[utoipa::path(get, path = "/setup", tag = "auth",
    responses((status = 200, body = SetupStatus)))]
pub async fn setup_status(State(state): State<AppState>) -> ApiResult<Json<SetupStatus>> {
    let users = sqlx::query_scalar!("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    Ok(Json(SetupStatus { needed: users == 0 }))
}

/// Creates the first admin account and signs it in. Only works while no
/// account exists.
#[utoipa::path(post, path = "/setup", tag = "auth", request_body = Credentials,
    responses((status = 201, body = LoginResponse), (status = 409, body = ErrorBody)))]
pub async fn setup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Credentials>,
) -> ApiResult<Response> {
    let username = check_username(&body.username)?;
    check_new_password(&body.password)?;
    let hash = hash_password_async(body.password).await?;
    let now = now();
    // Insert only if the table is empty, atomically.
    let id = sqlx::query_scalar!(
        r#"INSERT INTO users (username, password_hash, role, created_at, updated_at)
           SELECT ?, ?, 'admin', ?, ? WHERE NOT EXISTS (SELECT 1 FROM users)
           RETURNING id AS "id!""#,
        username,
        hash,
        now,
        now
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::Conflict("Setup is already done. Sign in instead.".into()))?;
    tracing::info!(%username, "first admin account created");
    login_response(&state, id, &headers, StatusCode::CREATED).await
}

/// Signs in and returns a session token (also set as a cookie).
#[utoipa::path(post, path = "/auth/login", tag = "auth", request_body = Credentials,
    responses((status = 200, body = LoginResponse), (status = 401, body = ErrorBody),
              (status = 429, body = ErrorBody)))]
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Credentials>,
) -> ApiResult<Response> {
    let id = verify_login(&state, body).await?;
    login_response(&state, id, &headers, StatusCode::OK).await
}

/// Both sign-in surfaces share password verification and throttling.
pub(super) async fn verify_login(state: &AppState, body: Credentials) -> ApiResult<i64> {
    let username = body.username.trim().to_owned();
    if !state.limiter.allowed(&username) {
        return Err(ApiError::TooManyRequests);
    }
    let row = sqlx::query!(
        r#"SELECT id AS "id!", password_hash FROM users WHERE username = ?"#,
        username
    )
    .fetch_optional(&state.db)
    .await?;
    // Verify against a dummy hash for unknown users so timing doesn't reveal them.
    let (id, hash) = match row {
        Some(r) => (Some(r.id), r.password_hash),
        None => (None, state.dummy_hash.clone()),
    };
    let ok = verify_password_async(body.password, hash).await;
    if let (true, Some(id)) = (ok, id) {
        state.limiter.succeeded(&username);
        Ok(id)
    } else {
        state.limiter.failed(&username);
        Err(ApiError::InvalidCredentials)
    }
}

/// Signs out the current session.
#[utoipa::path(post, path = "/auth/logout", tag = "auth",
    responses((status = 204)), security(("bearer" = []), ("cookie" = [])))]
pub async fn logout(State(state): State<AppState>, p: Principal) -> ApiResult<Response> {
    if let Some(id) = p.session_id {
        let player = super::connect::player_id(&state, &p).await.ok();
        sqlx::query!("DELETE FROM sessions WHERE id = ?", id)
            .execute(&state.db)
            .await?;
        if let Some(player) = player {
            super::connect::remove_player(&state.connect, &player);
        }
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().insert(SET_COOKIE, session_cookie("", 0));
    Ok(res)
}

/// The signed-in user and what they may do.
#[utoipa::path(get, path = "/auth/me", tag = "auth",
    responses((status = 200, body = Me), (status = 401, body = ErrorBody)),
    security(("bearer" = []), ("cookie" = [])))]
pub async fn me(State(state): State<AppState>, p: Principal) -> ApiResult<Json<Me>> {
    Ok(Json(me_for(&state, &p).await?))
}

/// A display name: trimmed, up to 80 characters; empty means none.
pub(crate) fn clean_display_name(name: &str) -> ApiResult<Option<String>> {
    let n = name.trim();
    if n.chars().any(char::is_control) {
        return Err(ApiError::BadRequest(
            "Names can't contain control characters.".into(),
        ));
    }
    if n.chars().count() > 80 {
        return Err(ApiError::BadRequest(
            "Use a name of up to 80 characters.".into(),
        ));
    }
    Ok((!n.is_empty()).then(|| n.to_owned()))
}

/// Changes your own profile.
#[utoipa::path(patch, path = "/auth/me", tag = "auth", request_body = ProfileUpdate,
    responses((status = 200, body = Me), (status = 400, body = ErrorBody)),
    security(("bearer" = []), ("cookie" = [])))]
pub async fn update_me(
    State(state): State<AppState>,
    p: Principal,
    Json(body): Json<ProfileUpdate>,
) -> ApiResult<Json<Me>> {
    if let Some(name) = body.display_name {
        let name = clean_display_name(&name)?;
        let now = now();
        sqlx::query!(
            "UPDATE users SET display_name = ?, updated_at = ? WHERE id = ?",
            name,
            now,
            p.user_id
        )
        .execute(&state.db)
        .await?;
    }
    Ok(Json(me_for(&state, &p).await?))
}

/// Changes your own password. Other sessions are signed out.
#[utoipa::path(put, path = "/auth/password", tag = "auth", request_body = PasswordChange,
    responses((status = 204), (status = 400, body = ErrorBody)),
    security(("bearer" = []), ("cookie" = [])))]
pub async fn change_password(
    State(state): State<AppState>,
    p: Principal,
    Json(body): Json<PasswordChange>,
) -> ApiResult<StatusCode> {
    let current = sqlx::query_scalar!("SELECT password_hash FROM users WHERE id = ?", p.user_id)
        .fetch_one(&state.db)
        .await?;
    if !verify_password_async(body.current_password, current).await {
        return Err(ApiError::BadRequest(
            "Your current password isn't right.".into(),
        ));
    }
    check_new_password(&body.new_password)?;
    let hash = hash_password_async(body.new_password).await?;
    let now = now();
    let keep = p.session_id.unwrap_or(-1);
    let mut tx = state.db.begin().await?;
    sqlx::query!(
        "UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?",
        hash,
        now,
        p.user_id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM sessions WHERE user_id = ? AND id != ?",
        p.user_id,
        keep
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Your API tokens (the tokens themselves are never shown again).
#[utoipa::path(get, path = "/auth/tokens", tag = "auth",
    responses((status = 200, body = Vec<ApiToken>)),
    security(("bearer" = []), ("cookie" = [])))]
pub async fn list_tokens(
    State(state): State<AppState>,
    p: Principal,
) -> ApiResult<Json<Vec<ApiToken>>> {
    let rows = sqlx::query!(
        r#"SELECT id AS "id!", name, scopes, created_at, last_used_at, expires_at
           FROM api_tokens WHERE user_id = ? ORDER BY created_at DESC"#,
        p.user_id
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| ApiToken {
                id: r.id,
                name: r.name,
                scopes: Scope::split(&r.scopes),
                created_at: r.created_at,
                last_used_at: r.last_used_at,
                expires_at: r.expires_at,
            })
            .collect(),
    ))
}

/// Creates an API token for an app or script. The token is shown once.
#[utoipa::path(post, path = "/auth/tokens", tag = "auth", request_body = NewApiToken,
    responses((status = 201, body = CreatedApiToken), (status = 400, body = ErrorBody)),
    security(("bearer" = []), ("cookie" = [])))]
pub async fn create_token(
    State(state): State<AppState>,
    p: Principal,
    Json(body): Json<NewApiToken>,
) -> ApiResult<(StatusCode, Json<CreatedApiToken>)> {
    // Only signed-in people create tokens; a token can't mint more tokens.
    if p.session_id.is_none() {
        return Err(ApiError::Forbidden);
    }
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::BadRequest(
            "Give the token a name of up to 100 characters.".into(),
        ));
    }
    if body.scopes.is_empty() {
        return Err(ApiError::BadRequest("Choose at least one scope.".into()));
    }
    if let Some(s) = body.scopes.iter().find(|s| !p.role.scopes().contains(s)) {
        return Err(ApiError::BadRequest(format!(
            "Your account can't grant the {} scope.",
            s.as_str()
        )));
    }
    let mut scopes = body.scopes.clone();
    scopes.sort_by_key(|s| s.as_str());
    scopes.dedup();
    let expires_at = body
        .expires_in_days
        .map(|d| now() + i64::from(d.max(1)) * 86_400);
    let (id, secret) = auth::create_api_token(&state, p.user_id, name, &scopes, expires_at).await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedApiToken {
            token: ApiToken {
                id,
                name: name.to_owned(),
                scopes,
                created_at: now(),
                last_used_at: None,
                expires_at,
            },
            secret,
        }),
    ))
}

/// Revokes one of your API tokens.
#[utoipa::path(delete, path = "/auth/tokens/{id}", tag = "auth",
    params(("id" = i64, Path)),
    responses((status = 204), (status = 404, body = ErrorBody)),
    security(("bearer" = []), ("cookie" = [])))]
pub async fn delete_token(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    let n = sqlx::query!(
        "DELETE FROM api_tokens WHERE id = ? AND user_id = ?",
        id,
        p.user_id
    )
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("token"));
    }
    Ok(StatusCode::NO_CONTENT)
}

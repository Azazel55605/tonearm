//! Accounts, sessions and API tokens (ADR 0007).
//!
//! - Passwords: Argon2id, PHC strings.
//! - Tokens: 32 random bytes, base64url, with a prefix saying what they are
//!   (`tas_` session, `tak_` API token, `tap_` player session). Only their
//!   SHA-256 is stored.
//! - Requests authenticate with `Authorization: Bearer <token>` or, for the
//!   admin UI in a browser, the `tonearm_session` cookie (`HttpOnly`,
//!   `SameSite=Strict`). The browser player uses its own path-scoped
//!   cookie, accepted exclusively by the player router.

use std::collections::HashMap;
use std::sync::Mutex;

use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::extract::FromRequestParts;
use axum::http::header::{AUTHORIZATION, COOKIE};
use axum::http::request::Parts;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::AppState;
use crate::db::now;
use crate::error::ApiError;

pub const SESSION_COOKIE: &str = "tonearm_session";
const SESSION_PREFIX: &str = "tas_";
const API_TOKEN_PREFIX: &str = "tak_";
pub(crate) const PLAYER_PREFIX: &str = "tap_";

/// Inserted only by the signed-in player router. Never fall back to the
/// administration cookie, even if a browser sends both cookies.
#[derive(Clone)]
pub(crate) struct PlayerCredential(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    User,
}

impl Role {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::User => "user",
        }
    }

    /// # Errors
    /// Returns an internal error for values the schema doesn't allow.
    pub fn parse(s: &str) -> Result<Self, ApiError> {
        match s {
            "admin" => Ok(Self::Admin),
            "user" => Ok(Self::User),
            other => Err(ApiError::Internal(format!("unknown role {other}"))),
        }
    }

    /// Scopes a person with this role has when signed in.
    #[must_use]
    pub fn scopes(self) -> &'static [Scope] {
        match self {
            Self::Admin => &[Scope::Read, Scope::Stream, Scope::Scan, Scope::Admin],
            Self::User => &[Scope::Read, Scope::Stream],
        }
    }
}

/// What a token may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Browse and search the library, read artwork.
    Read,
    /// Stream audio.
    Stream,
    /// Start and watch library scans.
    Scan,
    /// Manage users, library folders and settings.
    Admin,
}

impl Scope {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Stream => "stream",
            Self::Scan => "scan",
            Self::Admin => "admin",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "read" => Some(Self::Read),
            "stream" => Some(Self::Stream),
            "scan" => Some(Self::Scan),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }

    #[must_use]
    pub fn join(scopes: &[Self]) -> String {
        scopes
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[must_use]
    pub fn split(s: &str) -> Vec<Self> {
        s.split_whitespace().filter_map(Self::parse).collect()
    }
}

/// Hashes a password with Argon2id. CPU-heavy: call from a blocking task.
///
/// # Errors
/// Returns an internal error if hashing fails.
pub fn hash_password(password: &str) -> Result<String, ApiError> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| ApiError::Internal(format!("password hashing: {e}")))
}

/// Checks a password against a stored hash. CPU-heavy: call from a blocking task.
#[must_use]
pub fn verify_password(password: &str, hash: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), hash)
        .is_ok()
}

/// Runs password hashing off the async runtime.
///
/// # Errors
/// Returns an internal error if hashing fails.
pub async fn hash_password_async(password: String) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
}

/// Checks a password off the async runtime.
pub async fn verify_password_async(password: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || verify_password(&password, &hash))
        .await
        .unwrap_or(false)
}

/// Minimum password length for new and changed passwords.
pub const MIN_PASSWORD_LEN: usize = 8;

/// # Errors
/// Returns a bad-request error describing what is wrong.
pub fn check_new_password(password: &str) -> Result<(), ApiError> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(ApiError::BadRequest(format!(
            "Use a password of at least {MIN_PASSWORD_LEN} characters."
        )));
    }
    Ok(())
}

/// # Errors
/// Returns a bad-request error describing what is wrong.
pub fn check_username(username: &str) -> Result<String, ApiError> {
    let u = username.trim();
    if u.is_empty() || u.chars().count() > 64 {
        return Err(ApiError::BadRequest(
            "Use a username of 1 to 64 characters.".into(),
        ));
    }
    if u.chars().any(char::is_control) {
        return Err(ApiError::BadRequest(
            "Usernames can't contain control characters.".into(),
        ));
    }
    Ok(u.to_owned())
}

#[must_use]
pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub(crate) fn new_token(prefix: &str) -> Result<(String, Vec<u8>), ApiError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| ApiError::Internal(format!("random: {e}")))?;
    let token = format!("{prefix}{}", URL_SAFE_NO_PAD.encode(bytes));
    let hash = hash_token(&token);
    Ok((token, hash))
}

/// Creates a session and returns its token.
///
/// # Errors
/// Returns an error if the database write fails.
pub async fn create_session(
    state: &AppState,
    user_id: i64,
    user_agent: Option<String>,
) -> Result<String, ApiError> {
    session_with_prefix(state, user_id, user_agent, SESSION_PREFIX).await
}

pub(crate) async fn session_with_prefix(
    state: &AppState,
    user_id: i64,
    user_agent: Option<String>,
    prefix: &str,
) -> Result<String, ApiError> {
    let (token, hash) = new_token(prefix)?;
    let now = now();
    let expires = now + i64::from(state.settings.config.auth.session_days) * 86_400;
    sqlx::query!(
        "INSERT INTO sessions (user_id, token_hash, user_agent, created_at, last_used_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?)",
        user_id,
        hash,
        user_agent,
        now,
        now,
        expires
    )
    .execute(&state.db)
    .await?;
    Ok(token)
}

/// Creates an API token and returns `(id, token)`.
///
/// # Errors
/// Returns an error if the database write fails.
pub async fn create_api_token(
    state: &AppState,
    user_id: i64,
    name: &str,
    scopes: &[Scope],
    expires_at: Option<i64>,
) -> Result<(i64, String), ApiError> {
    let (token, hash) = new_token(API_TOKEN_PREFIX)?;
    let scopes = Scope::join(scopes);
    let now = now();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO api_tokens (user_id, name, token_hash, scopes, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        user_id,
        name,
        hash,
        scopes,
        now,
        expires_at
    )
    .fetch_one(&state.db)
    .await?;
    Ok((id, token))
}

/// The signed-in person (or token) making a request.
#[derive(Debug, Clone)]
pub struct Principal {
    pub user_id: i64,
    pub username: String,
    pub role: Role,
    pub scopes: Vec<Scope>,
    /// Set when authenticated with a session (not an API token).
    pub session_id: Option<i64>,
    /// Opaque identity for this particular login or API token. Database row
    /// numbers can be issued again after logout. Keep the verifier private.
    pub(crate) login_key: [u8; 32],
}

impl Principal {
    /// # Errors
    /// Returns [`ApiError::Forbidden`] if the scope is missing.
    pub fn require(&self, scope: Scope) -> Result<(), ApiError> {
        if self.scopes.contains(&scope) {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

fn token_from(parts: &Parts) -> Option<String> {
    if let Some(v) = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(t) = v
            .strip_prefix("Bearer ")
            .or_else(|| v.strip_prefix("bearer "))
    {
        return Some(t.trim().to_owned());
    }
    parts
        .headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .find(|(k, _)| *k == SESSION_COOKIE)
        .map(|(_, v)| v.to_owned())
}

/// Looks up a token.
///
/// # Errors
/// Returns an error if the database read fails.
pub async fn authenticate(state: &AppState, token: &str) -> Result<Option<Principal>, ApiError> {
    authenticate_for(state, token, false).await
}

pub(crate) async fn authenticate_for(
    state: &AppState,
    token: &str,
    player: bool,
) -> Result<Option<Principal>, ApiError> {
    let hash = hash_token(token);
    let now = now();
    if token.starts_with(if player {
        PLAYER_PREFIX
    } else {
        SESSION_PREFIX
    }) {
        let row = sqlx::query!(
            r#"SELECT s.id AS "session_id!", s.last_used_at, u.id AS "user_id!", u.username, u.role
               FROM sessions s JOIN users u ON u.id = s.user_id
               WHERE s.token_hash = ? AND s.expires_at > ?"#,
            hash,
            now
        )
        .fetch_optional(&state.db)
        .await?;
        let Some(r) = row else { return Ok(None) };
        // Sliding expiry; written at most once a minute per session.
        if now - r.last_used_at > 60 {
            let expires = now + i64::from(state.settings.config.auth.session_days) * 86_400;
            sqlx::query!(
                "UPDATE sessions SET last_used_at = ?, expires_at = ? WHERE id = ?",
                now,
                expires,
                r.session_id
            )
            .execute(&state.db)
            .await?;
        }
        let role = if player {
            Role::User
        } else {
            Role::parse(&r.role)?
        };
        return Ok(Some(Principal {
            user_id: r.user_id,
            username: r.username,
            role,
            scopes: role.scopes().to_vec(),
            session_id: Some(r.session_id),
            login_key: Sha256::digest(&hash).into(),
        }));
    }
    if !player && token.starts_with(API_TOKEN_PREFIX) {
        let row = sqlx::query!(
            r#"SELECT t.id AS "token_id!", t.scopes, t.last_used_at, u.id AS "user_id!", u.username, u.role
               FROM api_tokens t JOIN users u ON u.id = t.user_id
               WHERE t.token_hash = ? AND (t.expires_at IS NULL OR t.expires_at > ?)"#,
            hash,
            now
        )
        .fetch_optional(&state.db)
        .await?;
        let Some(r) = row else { return Ok(None) };
        if r.last_used_at.is_none_or(|t| now - t > 60) {
            sqlx::query!(
                "UPDATE api_tokens SET last_used_at = ? WHERE id = ?",
                now,
                r.token_id
            )
            .execute(&state.db)
            .await?;
        }
        let role = Role::parse(&r.role)?;
        // A token never has more than its owner's role allows today.
        let scopes = Scope::split(&r.scopes)
            .into_iter()
            .filter(|s| role.scopes().contains(s))
            .collect();
        return Ok(Some(Principal {
            user_id: r.user_id,
            username: r.username,
            role,
            scopes,
            session_id: None,
            login_key: Sha256::digest(&hash).into(),
        }));
    }
    Ok(None)
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        if let Some(PlayerCredential(token)) = parts.extensions.get::<PlayerCredential>() {
            return authenticate_for(state, token, true)
                .await?
                .ok_or(ApiError::Unauthorized);
        }
        let token = token_from(parts).ok_or(ApiError::Unauthorized)?;
        authenticate(state, &token)
            .await?
            .ok_or(ApiError::Unauthorized)
    }
}

/// Slows down password guessing: after `MAX_FAILURES` failed logins for a
/// username within `WINDOW` seconds, further attempts are refused until the
/// window passes.
#[derive(Debug, Default)]
pub struct LoginLimiter {
    failures: Mutex<HashMap<String, (u32, i64)>>,
}

impl LoginLimiter {
    const MAX_FAILURES: u32 = 10;
    const WINDOW: i64 = 15 * 60;

    #[must_use]
    pub fn allowed(&self, username: &str) -> bool {
        let key = username.to_lowercase();
        let map = self
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.get(&key)
            .is_none_or(|(n, since)| *n < Self::MAX_FAILURES || now() - since > Self::WINDOW)
    }

    pub fn failed(&self, username: &str) {
        let key = username.to_lowercase();
        let mut map = self
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = now();
        let entry = map.entry(key).or_insert((0, now));
        if now - entry.1 > Self::WINDOW {
            *entry = (0, now);
        }
        entry.0 += 1;
    }

    pub fn succeeded(&self, username: &str) {
        let mut map = self
            .failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.remove(&username.to_lowercase());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_hash_with_argon2id_and_verify() {
        let h = hash_password("correct horse").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("x", "not a hash"));
    }

    #[test]
    fn tokens_are_random_prefixed_and_hashed() {
        let (a, ha) = new_token(SESSION_PREFIX).unwrap();
        let (b, _) = new_token(SESSION_PREFIX).unwrap();
        assert_ne!(a, b);
        assert!(a.starts_with("tas_"));
        assert_eq!(a.len(), 4 + 43);
        assert_eq!(ha, hash_token(&a));
        assert_eq!(ha.len(), 32);
    }

    #[test]
    fn scopes_round_trip_and_follow_roles() {
        let s = Scope::join(&[Scope::Read, Scope::Stream]);
        assert_eq!(s, "read stream");
        assert_eq!(
            Scope::split("read bogus stream"),
            [Scope::Read, Scope::Stream]
        );
        assert!(!Role::User.scopes().contains(&Scope::Admin));
        assert!(Role::Admin.scopes().contains(&Scope::Scan));
    }

    #[test]
    fn limiter_blocks_after_repeated_failures() {
        let l = LoginLimiter::default();
        for _ in 0..LoginLimiter::MAX_FAILURES {
            assert!(l.allowed("Ann"));
            l.failed("ann");
        }
        assert!(!l.allowed("ANN"));
        assert!(l.allowed("bob"));
        l.succeeded("ann");
        assert!(l.allowed("ann"));
    }

    #[test]
    fn validates_usernames_and_passwords() {
        assert_eq!(check_username("  ann ").unwrap(), "ann");
        assert!(check_username("   ").is_err());
        assert!(check_new_password("short").is_err());
        assert!(check_new_password("long enough").is_ok());
    }
}

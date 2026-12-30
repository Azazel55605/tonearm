//! A music card is a reference. Only a signed-in listener or a separately
//! paired reader can resolve one. No card or automation token is a login.
mod admin;
mod cards;
mod face;
mod home;
mod output;
mod pairing;
mod print;
mod selection;

use super::rooms::{Endpoint, Target};
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as DbJson;
use tonearm_listening::now_ms;
use utoipa_axum::{router::OpenApiRouter, routes};

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(admin::list))
        .routes(routes!(admin::edit, admin::revoke))
        .routes(routes!(admin::choices))
        .routes(routes!(admin::reprint))
        .routes(routes!(output::directory))
        .routes(routes!(cards::list, cards::create))
        .routes(routes!(cards::get, cards::edit, cards::revoke))
        .routes(routes!(cards::play))
        .routes(routes!(print::render))
        .routes(routes!(pairing::list, pairing::create))
        .routes(routes!(pairing::delete, pairing::edit))
        .routes(routes!(pairing::reader, pairing::scan))
        .routes(routes!(home::snapshot, home::control))
}

fn login(p: &Principal) -> ApiResult<i64> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    p.session_id.ok_or(ApiError::Forbidden)?;
    Ok(p.user_id)
}

fn bad(message: &str) -> ApiError {
    ApiError::BadRequest(message.into())
}

fn label(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(bad("Enter a name of 1–100 characters."));
    }
    Ok(name.into())
}

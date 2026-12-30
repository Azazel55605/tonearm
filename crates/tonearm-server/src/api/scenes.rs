//! Private, versioned scene definitions. A write can never activate a player.
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};
use axum::{Json, extract::State};
use sqlx::types::Json as DbJson;
use tonearm_core::scenes::{Catalog, Scene};

#[utoipa::path(get,path="/scenes",tag="scenes",responses((status=200,body=serde_json::Value)),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Catalog>> {
    p.require(Scope::Read)?;
    let row: Option<(i64, DbJson<Vec<Scene>>)> =
        sqlx::query_as("SELECT revision, scenes FROM listening_scenes WHERE user_id=?")
            .bind(p.user_id)
            .fetch_optional(&s.db)
            .await?;
    Ok(Json(row.map_or_else(
        Catalog::default,
        |(revision, DbJson(scenes))| Catalog { revision, scenes },
    )))
}

#[utoipa::path(put,path="/scenes",tag="scenes",request_body=serde_json::Value,responses((status=200,body=serde_json::Value),(status=409,description="The collection changed")),security(("bearer"=["read","stream"]),("cookie"=[])))]
pub async fn save(
    State(s): State<AppState>,
    p: Principal,
    Json(mut catalog): Json<Catalog>,
) -> ApiResult<Json<Catalog>> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    catalog.validate().map_err(ApiError::BadRequest)?;
    let result = if catalog.revision == 0 {
        sqlx::query("INSERT INTO listening_scenes(user_id,revision,scenes) VALUES(?,1,?) ON CONFLICT(user_id) DO NOTHING")
            .bind(p.user_id).bind(DbJson(&catalog.scenes)).execute(&s.db).await?
    } else {
        sqlx::query("UPDATE listening_scenes SET scenes=?,revision=revision+1 WHERE user_id=? AND revision=?")
            .bind(DbJson(&catalog.scenes)).bind(p.user_id).bind(catalog.revision).execute(&s.db).await?
    };
    if result.rows_affected() != 1 {
        return Err(ApiError::Conflict(
            "Another player changed these scenes. Review both versions before saving.".into(),
        ));
    }
    catalog.revision += 1;
    Ok(Json(catalog))
}

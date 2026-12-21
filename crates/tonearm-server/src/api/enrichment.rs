//! Only administrators can enable external traffic or change shared matches.

use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;
use utoipa::ToSchema;

use crate::AppState;
use crate::auth::{Principal, Scope};
use crate::enrichment::acoustid::{
    AcoustidOptions, AcoustidSummary, RecordingDecision, RecordingMatch,
};
use crate::enrichment::{AlbumMatch, MatchAction, OnlineSources};
use crate::error::ApiResult;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EnrichmentSummary {
    settings: OnlineSources,
    pending: i64,
    matched: i64,
    covers: i64,
    lyrics: i64,
    review_count: i64,
    review: Vec<AlbumMatch>,
}

async fn summary(state: &AppState) -> ApiResult<Json<EnrichmentSummary>> {
    let settings = state.enrichment.settings().await?;
    let (matched, covers, lyrics, review_count): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM album_matches WHERE status IN ('matched','selected')),
        (SELECT COUNT(*) FROM album_matches WHERE cover_id IS NOT NULL),
        (SELECT COUNT(*) FROM lyric_cache WHERE text IS NOT NULL),
        (SELECT COUNT(*) FROM album_matches WHERE status='review')",
    )
    .fetch_one(&state.db)
    .await?;
    let pending = sqlx::query_scalar(
        "SELECT COUNT(*) FROM album_lookups WHERE (? AND metadata_at<=?) OR (? AND cover_at<=?)",
    )
    .bind(settings.music_brainz)
    .bind(crate::db::now())
    .bind(settings.cover_art)
    .bind(crate::db::now())
    .fetch_one(&state.db)
    .await?;
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT album_id FROM album_matches WHERE status='review' ORDER BY album_id LIMIT 10",
    )
    .fetch_all(&state.db)
    .await?;
    let mut review = Vec::new();
    for id in ids {
        review.push(state.enrichment.details(id).await?);
    }
    Ok(Json(EnrichmentSummary {
        settings,
        pending,
        matched,
        covers,
        lyrics,
        review_count,
        review,
    }))
}

/// Online sources, cached result counts and the first ten pending album decisions.
#[utoipa::path(get,path="/library/enrichment",tag="library",
    responses((status=200,body=EnrichmentSummary)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn get(
    State(state): State<AppState>,
    p: Principal,
) -> ApiResult<Json<EnrichmentSummary>> {
    p.require(Scope::Admin)?;
    summary(&state).await
}

/// Choose which online services can receive library metadata.
#[utoipa::path(put,path="/library/enrichment",tag="library",request_body=OnlineSources,
    responses((status=200,body=EnrichmentSummary)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn configure(
    State(state): State<AppState>,
    p: Principal,
    Json(options): Json<OnlineSources>,
) -> ApiResult<Json<EnrichmentSummary>> {
    p.require(Scope::Admin)?;
    state.enrichment.configure(options).await?;
    summary(&state).await
}

/// Inspect the selected edition, cover source and possible matches.
#[utoipa::path(get,path="/albums/{id}/enrichment",tag="library",params(("id"=i64,Path)),
    responses((status=200,body=AlbumMatch)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn album_match(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<AlbumMatch>> {
    p.require(Scope::Admin)?;
    state.enrichment.details(id).await.map(Json)
}

/// Choose a release, restore local-only metadata, or reset automatic matching.
#[utoipa::path(put,path="/albums/{id}/enrichment",tag="library",params(("id"=i64,Path)),request_body=MatchAction,
    responses((status=200,body=AlbumMatch)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn set_match(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(action): Json<MatchAction>,
) -> ApiResult<Json<AlbumMatch>> {
    p.require(Scope::Admin)?;
    state.enrichment.decide(id, action).await.map(Json)
}

/// Inspect recording lookup permissions, progress and uncertain matches. Keys are write-only.
#[utoipa::path(get,path="/library/acoustid",tag="library",
    responses((status=200,body=AcoustidSummary)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn acoustid(
    State(state): State<AppState>,
    p: Principal,
) -> ApiResult<Json<AcoustidSummary>> {
    p.require(Scope::Admin)?;
    state.enrichment.acoustid_summary().await.map(Json)
}

/// Configure consent and keys for the shared library.
#[utoipa::path(put,path="/library/acoustid",tag="library",request_body=AcoustidOptions,
    responses((status=200,body=AcoustidSummary)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn set_acoustid(
    State(state): State<AppState>,
    p: Principal,
    Json(options): Json<AcoustidOptions>,
) -> ApiResult<Json<AcoustidSummary>> {
    p.require(Scope::Admin)?;
    state.enrichment.configure_acoustid(options).await?;
    state.enrichment.acoustid_summary().await.map(Json)
}

/// Inspect file identifiers and the current set of recording candidates.
#[utoipa::path(get,path="/tracks/{id}/acoustid",tag="library",params(("id"=i64,Path)),
    responses((status=200,body=RecordingMatch)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn recording(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<RecordingMatch>> {
    p.require(Scope::Admin)?;
    state.enrichment.recording(id).await.map(Json)
}

/// Queue an identification, choose a listed recording, or restore local tags.
#[utoipa::path(put,path="/tracks/{id}/acoustid",tag="library",params(("id"=i64,Path)),request_body=RecordingDecision,
    responses((status=200,body=RecordingMatch)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(crate) async fn decide_recording(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(choice): Json<RecordingDecision>,
) -> ApiResult<Json<RecordingMatch>> {
    p.require(Scope::Admin)?;
    state
        .enrichment
        .decide_recording(id, choice)
        .await
        .map(Json)
}

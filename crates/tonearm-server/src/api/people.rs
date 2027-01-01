//! Tag credits link directly to recordings. Administrators alone can send
//! a name to MusicBrainz or attach a profile to a shared library identity.
use super::{
    dto::Paging,
    library::{self, TrackRow},
};
use crate::{
    AppState,
    auth::{Principal, Role, Scope},
    enrichment::{
        origins::{OriginAction, OriginLookup, OriginStatus},
        people::Decision,
    },
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub(super) struct Search {
    q: Option<String>,
    review: Option<bool>,
    offset: Option<i64>,
    limit: Option<i64>,
}

/// Find credited people, including those awaiting review.
#[utoipa::path(get,path="/library/people",tag="library",params(Search),
    responses((status=200,body=Object)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn list(
    State(s): State<AppState>,
    p: Principal,
    Query(search): Query<Search>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    let (offset, limit) = Paging {
        offset: search.offset,
        limit: search.limit,
    }
    .resolve();
    let review = search.review.unwrap_or_default();
    let query = search.q.unwrap_or_default().trim().to_lowercase();
    if query.len() > 256 {
        return Err(ApiError::BadRequest("Search for a shorter name.".into()));
    }
    let mut tx = s.db.begin().await?;
    macro_rules! filtered {
        () => {
            " FROM contributor_names n LEFT JOIN person_matches m ON m.person=n.person
          WHERE (?1='' OR instr(lower(n.name),?1)>0) AND (NOT ?2 OR m.status='review')"
        };
    }
    let total: i64 = sqlx::query_scalar(concat!("SELECT count(*)", filtered!()))
        .bind(&query)
        .bind(review)
        .fetch_one(&mut *tx)
        .await?;
    let rows: Vec<sqlx::types::Json<Value>> = sqlx::query_scalar(concat!(
        "SELECT json_object(
        'id',n.person,'name',n.name,'musicBrainzId',n.mbid,'trackCount',n.tracks,
        'status',coalesce(m.status,'local'))",
        filtered!(),
        " ORDER BY n.name COLLATE NOCASE,n.person LIMIT ?3 OFFSET ?4"
    ))
    .bind(&query)
    .bind(review)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *tx)
    .await?;
    Ok(Json(
        json!({"items":rows,"total":total,"offset":offset,"limit":limit}),
    ))
}

/// Browse a local credit with all its recordings and any confirmed profile.
#[utoipa::path(get,path="/people/{person}",tag="library",params(("person"=String,Path),Paging),
    responses((status=200,body=Object)),security(("bearer"=["read"]),("cookie"=[])))]
pub(super) async fn recordings(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Query(page): Query<Paging>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Read)?;
    let mut detail = s.enrichment.person(&id, false).await?;
    let (offset, limit) = page.resolve();
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM contributors WHERE person=?")
        .bind(&id)
        .fetch_one(&s.db)
        .await?;
    let rows: Vec<TrackRow> = sqlx::query_as(
        "SELECT td.* FROM contributors c JOIN track_details td ON td.id=c.track_id
         WHERE c.person=? ORDER BY td.album_id,coalesce(td.disc_number,1),
         coalesce(td.track_number,1000000),td.id LIMIT ? OFFSET ?",
    )
    .bind(id)
    .bind(limit)
    .bind(offset)
    .fetch_all(&s.db)
    .await?;
    let items = rows
        .into_iter()
        .map(|r| library::track_dto(r, p.role == Role::Admin))
        .collect::<Vec<_>>();
    detail["items"] = json!(items);
    detail["total"] = json!(total);
    detail["offset"] = json!(offset);
    detail["limit"] = json!(limit);
    Ok(Json(detail))
}

/// Current shared decision and private review candidates.
#[utoipa::path(get,path="/people/{person}/match",tag="library",params(("person"=String,Path)),
    responses((status=200,body=Object)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn detail(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    Ok(Json(s.enrichment.person(&id, true).await?))
}

/// Look up a tagged ID or search for candidates, select a profile, ignore or reset.
#[utoipa::path(put,path="/people/{person}/match",tag="library",params(("person"=String,Path)),request_body=Decision,
    responses((status=200,body=Object)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn decide(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(action): Json<Decision>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    Ok(Json(s.enrichment.decide_person(&id, action).await?))
}

/// Preview an origin from an explicit MusicBrainz and Open-Meteo request.
#[utoipa::path(post,path="/discovery/origin/lookup",tag="library",request_body=OriginLookup,
    responses((status=200,body=Object)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn lookup_origin(
    State(s): State<AppState>,
    p: Principal,
    Json(input): Json<OriginLookup>,
) -> ApiResult<Json<Value>> {
    p.require(Scope::Admin)?;
    Ok(Json(s.enrichment.lookup_origin(input).await?))
}

/// Read progress without performing any external lookups.
#[utoipa::path(get,path="/discovery/origin/placement",tag="library",
    responses((status=200,body=OriginStatus)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn placement(
    State(s): State<AppState>,
    p: Principal,
) -> ApiResult<Json<OriginStatus>> {
    p.require(Scope::Admin)?;
    Ok(Json(s.enrichment.origin_status().await?))
}

/// Run once, stop, or independently opt into placement after scans.
#[utoipa::path(post,path="/discovery/origin/placement",tag="library",request_body=OriginAction,
    responses((status=200,body=OriginStatus)),security(("bearer"=["admin"]),("cookie"=[])))]
pub(super) async fn control_placement(
    State(s): State<AppState>,
    p: Principal,
    Json(input): Json<OriginAction>,
) -> ApiResult<Json<OriginStatus>> {
    p.require(Scope::Admin)?;
    Ok(Json(s.enrichment.control_origins(input).await?))
}

use super::{
    ApiError, ApiResult, AppState, DbJson, Deserialize, HeaderMap, Json, Path, Principal, Scope,
    Serialize, State, StatusCode, Target, Value, bad, cards, json, label, login, now_ms, output,
    selection,
};
use crate::auth::{hash_token, new_token};
use axum::http::header::AUTHORIZATION;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Grant {
    pub output: Target,
    #[serde(default)]
    pub transport: bool,
    #[serde(default)]
    pub volume: bool,
    #[serde(default)]
    pub metadata: bool,
    #[serde(default)]
    pub scenes: Vec<String>,
    #[serde(default)]
    pub cards: Vec<CardGrant>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CardGrant {
    pub id: String,
    pub revision: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Policy {
    Reader {
        name: String,
        output: Target,
        #[serde(default)]
        pause_history: bool,
    },
    HomeAssistant {
        name: String,
        outputs: Vec<Grant>,
    },
}
#[derive(sqlx::FromRow)]
pub(super) struct Pairing {
    pub id: String,
    pub owner: i64,
    pub policy: DbJson<Policy>,
    sequence: i64,
    held: Option<String>,
    created_at: i64,
}

impl Pairing {
    fn view(&self) -> Value {
        json!({"id":self.id,"policy":self.policy.0,"createdAt":self.created_at})
    }
}

async fn validate(s: &AppState, p: &Principal, policy: &mut Policy) -> ApiResult<&'static str> {
    match policy {
        Policy::Reader {
            name,
            output: target,
            ..
        } => {
            *name = label(name)?;
            output::resolve(s, p.user_id, target.clone()).await?;
            Ok("tar_")
        }
        Policy::HomeAssistant { name, outputs } => {
            p.require(Scope::Admin)?;
            *name = label(name)?;
            if !(1..=32).contains(&outputs.len()) {
                return Err(bad("Choose 1–32 outputs."));
            }
            let scenes = selection::scenes(s, p.user_id).await?;
            for (i, g) in outputs.iter().enumerate() {
                if outputs[..i].iter().any(|prior| prior.output == g.output) || g.scenes.len() > 64
                {
                    return Err(bad("Choose each output once and up to 64 scenes."));
                }
                let (ep, snap) = output::resolve(s, p.user_id, g.output.clone()).await?;
                if g.cards.len() > 32 {
                    return Err(bad("Choose up to 32 music cards per output."));
                }
                for (i, c) in g.cards.iter().enumerate() {
                    if g.cards[..i].iter().any(|x| x.id == c.id) {
                        return Err(bad("Choose each music card once."));
                    }
                    cards::approved(s, p.user_id, c).await?;
                }
                for (j, id) in g.scenes.iter().enumerate() {
                    if g.scenes[..j].contains(id)
                        || !scenes.iter().any(|sc| {
                            sc.id == *id
                                && output::supports(s, p.user_id, &ep.target, &snap, sc, true)
                        })
                    {
                        return Err(bad("Choose supported scenes for this output."));
                    }
                }
            }
            Ok("tah_")
        }
    }
}

#[utoipa::path(get,path="/jukebox/pairings",tag="jukebox",responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Value>> {
    let pairs = sqlx::query_as::<_, Pairing>(
        "SELECT * FROM automation_pairings WHERE owner=? ORDER BY created_at DESC",
    )
    .bind(login(&p)?)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(json!(
        pairs.iter().map(Pairing::view).collect::<Vec<_>>()
    )))
}

#[utoipa::path(post,path="/jukebox/pairings",tag="jukebox",request_body=Value,responses((status=201,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn create(
    State(s): State<AppState>,
    p: Principal,
    Json(mut policy): Json<Policy>,
) -> ApiResult<(StatusCode, HeaderMap, Json<Value>)> {
    let owner = login(&p)?;
    let (token, hash) = new_token(validate(&s, &p, &mut policy).await?)?;
    let pair = sqlx::query_as::<_, Pairing>(
        "INSERT INTO automation_pairings(owner,token_hash,policy,created_at)
        VALUES(?,?,?,?) RETURNING *",
    )
    .bind(owner)
    .bind(hash)
    .bind(DbJson(policy))
    .bind(now_ms())
    .fetch_one(&s.db)
    .await?;
    let mut v = pair.view();
    v["token"] = json!(token);
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    Ok((StatusCode::CREATED, headers, Json(v)))
}
/// The signed-in owner can redirect the next scan. Keep the existing key and
/// removal requirement, invalidating any edge queued for the previous output.
#[utoipa::path(put,path="/jukebox/pairings/{id}",params(("id"=String,Path)),tag="jukebox",request_body=Value,responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn edit(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(mut policy): Json<Policy>,
) -> ApiResult<Json<Value>> {
    let owner = login(&p)?;
    if !matches!(policy, Policy::Reader { .. }) {
        return Err(bad("Only reader settings can be changed."));
    }
    validate(&s, &p, &mut policy).await?;
    let pair = sqlx::query_as::<_, Pairing>(
        "UPDATE automation_pairings SET policy=?, sequence=sequence+1
         WHERE owner=? AND id=? AND json_extract(policy,'$.type')='reader' RETURNING *",
    )
    .bind(DbJson(policy))
    .bind(owner)
    .bind(id)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::NotFound("reader"))?;
    Ok(Json(pair.view()))
}

#[utoipa::path(delete,path="/jukebox/pairings/{id}",params(("id"=String,Path)),tag="jukebox",responses((status=204)),security(("bearer"=[]),("cookie"=[])))]
pub async fn delete(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if sqlx::query("DELETE FROM automation_pairings WHERE id=? AND owner=?")
        .bind(id)
        .bind(login(&p)?)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::NotFound("pairing"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn authenticate(s: &AppState, h: &HeaderMap, kind: &str) -> ApiResult<Pairing> {
    let token = h
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|t| t.starts_with(kind) && t.len() == 47)
        .ok_or(ApiError::Unauthorized)?;
    sqlx::query_as(
        "SELECT a.* FROM automation_pairings a JOIN users u ON u.id=a.owner
        WHERE a.token_hash=? AND (?='tar_' OR u.role='admin')",
    )
    .bind(hash_token(token))
    .bind(kind)
    .fetch_optional(&s.db)
    .await?
    .ok_or(ApiError::Unauthorized)
}

fn state(sequence: i64, present: bool, action: &str) -> Json<Value> {
    Json(json!({"serverMs":now_ms(),"sequence":sequence,"present":present,"action":action}))
}

#[utoipa::path(get,path="/jukebox/reader",tag="jukebox",responses((status=200,body=Value)),security(("bearer"=[])))]
pub async fn reader(State(s): State<AppState>, h: HeaderMap) -> ApiResult<Json<Value>> {
    let pair = authenticate(&s, &h, "tar_").await?;
    Ok(state(pair.sequence, pair.held.is_some(), "ready"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Event {
    sequence: i64,
    observed_at: i64,
    card: Option<String>,
}

/// Claim an edge before starting playback. A duplicate, queued retry or a held
/// tag after a server restart must never start a second song. An offline room
/// consumes the edge too, and explicit removal is required to try again.
#[utoipa::path(post,path="/jukebox/reader",tag="jukebox",request_body=Value,responses((status=200,body=Value),(status=409)),security(("bearer"=[])))]
pub async fn scan(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(e): Json<Event>,
) -> ApiResult<Json<Value>> {
    let pair = authenticate(&s, &h, "tar_").await?;
    let Policy::Reader {
        output,
        pause_history,
        ..
    } = pair.policy.0
    else {
        return Err(ApiError::Forbidden);
    };
    if pair.sequence.checked_add(1) != Some(e.sequence) || now_ms().abs_diff(e.observed_at) > 10000
    {
        return Err(ApiError::Conflict(
            "Stale reader event. Check the reader clock and sequence.".into(),
        ));
    }
    let id = e.card.as_deref().map(cards::parse).transpose()?;
    let held = id.and(pair.held.as_deref()).or(id);
    let changed =
        sqlx::query("UPDATE automation_pairings SET sequence=?,held=? WHERE id=? AND sequence=?")
            .bind(e.sequence)
            .bind(held)
            .bind(&pair.id)
            .bind(pair.sequence)
            .execute(&s.db)
            .await?;
    if changed.rows_affected() != 1 {
        return Err(ApiError::Conflict(
            "Reader state changed. Read the current sequence.".into(),
        ));
    }
    let Some(id) = id else {
        return Ok(state(e.sequence, false, "removed"));
    };
    if pair.held.is_some() {
        return Ok(state(e.sequence, true, "held"));
    }
    let card = cards::lookup(&s, pair.owner, id).await?;
    cards::start(&s, pair.owner, &card, Some(output), pause_history).await?;
    Ok(state(e.sequence, true, "started"))
}

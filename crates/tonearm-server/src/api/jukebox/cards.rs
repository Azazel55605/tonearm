use super::{
    ApiError, ApiResult, AppState, DbJson, Deserialize, Json, Path, Principal, State, StatusCode,
    Target, Value, bad, json, label, login, now_ms, output,
    selection::{Info, Playback, Selection},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub(super) selection: Selection,
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) shared: bool,
    pub(super) revision: Option<i64>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Card {
    pub id: String,
    pub owner: i64,
    pub selection: DbJson<Selection>,
    album_id: Option<i64>,
    pub label: String,
    shared: bool,
    pub revision: i64,
    updated_at: i64,
}

fn missing() -> ApiError {
    ApiError::NotFound("music card")
}
pub(super) fn changed() -> ApiError {
    ApiError::Conflict("The card changed. Preview it again.".into())
}

impl Card {
    pub fn uri(&self) -> String {
        format!("tonearm://card/{}", self.id)
    }

    fn view(&self, user: i64) -> Value {
        let mut v = json!({"id":self.id,"uri":self.uri(),"label":self.label,"shared":self.shared,
            "mine":self.owner==user,"revision":self.revision,"updatedAt":self.updated_at});
        if self.owner == user {
            v["selection"] = json!(self.selection.0);
        }
        v
    }

    pub async fn info(&self, s: &AppState) -> ApiResult<Info> {
        if self.selection.album() != self.album_id {
            return Err(ApiError::NotFound("album"));
        }
        self.selection.info(s, self.owner).await
    }

    async fn preview(&self, s: &AppState, user: i64) -> ApiResult<Value> {
        let mut view = self.view(user);
        view["info"] = json!(self.info(s).await?);
        Ok(view)
    }
}

pub(super) fn parse(text: &str) -> ApiResult<&str> {
    let id = text.strip_prefix("tonearm://card/").unwrap_or(text);
    if id.len() != 32
        || !id
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    {
        return Err(bad("Scan a Tonearm music card."));
    }
    Ok(id)
}

pub(super) async fn lookup(s: &AppState, user: i64, id: &str) -> ApiResult<Card> {
    sqlx::query_as("SELECT * FROM music_cards WHERE id=? AND (owner=? OR shared=1)")
        .bind(parse(id)?)
        .bind(user)
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(missing)
}

#[utoipa::path(get,path="/jukebox/cards",tag="jukebox",responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Value>> {
    let user = login(&p)?;
    let rows = sqlx::query_as::<_, Card>(
        "SELECT * FROM music_cards WHERE owner=? ORDER BY updated_at DESC,id",
    )
    .bind(user)
    .fetch_all(&s.db)
    .await?;
    Ok(Json(json!(
        rows.iter().map(|c| c.view(user)).collect::<Vec<_>>()
    )))
}

pub(super) async fn save(
    s: &AppState,
    user: i64,
    id: Option<String>,
    draft: Draft,
) -> ApiResult<Json<Value>> {
    let info = draft.selection.info(s, user).await?;
    let name = draft
        .label
        .as_deref()
        .map(label)
        .transpose()?
        .unwrap_or_else(|| info.title.chars().take(100).collect());
    let card = if let Some(id) = id {
        sqlx::query_as::<_, Card>(
            "UPDATE music_cards SET selection=?,album_id=?,label=?,shared=?,
          revision=revision+1,updated_at=?
          WHERE id=? AND owner=? AND revision=? RETURNING *",
        )
        .bind(DbJson(&draft.selection))
        .bind(draft.selection.album())
        .bind(name)
        .bind(draft.shared)
        .bind(now_ms())
        .bind(id)
        .bind(user)
        .bind(draft.revision.ok_or_else(changed)?)
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(changed)?
    } else {
        sqlx::query_as::<_, Card>(
            "INSERT INTO music_cards(owner,selection,album_id,label,shared,updated_at)
            VALUES(?,?,?,?,?,?) RETURNING *",
        )
        .bind(user)
        .bind(DbJson(&draft.selection))
        .bind(draft.selection.album())
        .bind(name)
        .bind(draft.shared)
        .bind(now_ms())
        .fetch_one(&s.db)
        .await?
    };
    let mut v = card.view(user);
    v["info"] = json!(info);
    Ok(Json(v))
}
#[utoipa::path(post,path="/jukebox/cards",tag="jukebox",request_body=Value,responses((status=201,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn create(
    State(s): State<AppState>,
    p: Principal,
    Json(d): Json<Draft>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    Ok((StatusCode::CREATED, save(&s, login(&p)?, None, d).await?))
}
#[utoipa::path(put,path="/jukebox/cards/{id}",params(("id"=String,Path)),tag="jukebox",request_body=Value,responses((status=200,body=Value),(status=409)),security(("bearer"=[]),("cookie"=[])))]
pub async fn edit(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(d): Json<Draft>,
) -> ApiResult<Json<Value>> {
    save(&s, login(&p)?, Some(id), d).await
}
#[utoipa::path(delete,path="/jukebox/cards/{id}",params(("id"=String,Path)),tag="jukebox",responses((status=204)),security(("bearer"=[]),("cookie"=[])))]
pub async fn revoke(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if sqlx::query("DELETE FROM music_cards WHERE id=? AND owner=?")
        .bind(id)
        .bind(login(&p)?)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get,path="/jukebox/cards/{id}",params(("id"=String,Path)),tag="jukebox",responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn get(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let user = login(&p)?;
    let card = lookup(&s, user, &id).await?;
    Ok(Json(card.preview(&s, user).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Play {
    revision: i64,
    output: Option<Target>,
    #[serde(default)]
    pause_history: bool,
}

#[utoipa::path(post,path="/jukebox/cards/{id}/play",params(("id"=String,Path)),tag="jukebox",request_body=Value,responses((status=200,body=Value),(status=409)),security(("bearer"=[]),("cookie"=[])))]
pub async fn play(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(req): Json<Play>,
) -> ApiResult<Json<Value>> {
    let user = login(&p)?;
    let card = lookup(&s, user, &id).await?;
    if card.revision != req.revision {
        return Err(changed());
    }
    start(&s, user, &card, req.output, req.pause_history)
        .await
        .map(Json)
}

pub(super) async fn start(
    s: &AppState,
    user: i64,
    card: &Card,
    target: Option<Target>,
    pause: bool,
) -> ApiResult<Value> {
    if card.selection.album() != card.album_id {
        return Err(ApiError::NotFound("album"));
    }
    let endpoint = if let Some(target) = target {
        Some(output::resolve(s, user, target).await?)
    } else {
        None
    };
    // Guests never receive private station seeds, folder paths or scene mappings.
    let mine = user == card.owner;
    let batch = !mine
        || endpoint
            .as_ref()
            .is_some_and(|(ep, _)| output::spin(&ep.target));
    let playback = card.selection.resolve(s, card.owner, batch).await?;
    if lookup(s, user, &card.id).await?.revision != card.revision {
        return Err(changed());
    }
    if let Some((ep, snap)) = endpoint {
        output::play(s, user, &ep, &snap, playback, pause, mine).await?;
        return Ok(json!({"type":"started","output":ep.target}));
    }
    Ok(match playback {
        Playback::Tracks(ids) => json!({"type":"tracks","ids":ids}),
        Playback::Radio(station) => json!({"type":"radio","station":station}),
        Playback::Scene(scene) if mine => json!({"type":"scene","id":scene.id,"definition":scene}),
        Playback::Scene(_) => return Err(ApiError::Forbidden),
    })
}

/// A reassignment always needs fresh permission from the HA administrator.
/// Scenes are authorized separately, even if a scene also has a card.
pub(super) async fn approved(
    s: &AppState,
    user: i64,
    grant: &super::pairing::CardGrant,
) -> ApiResult<Card> {
    let card = lookup(s, user, &grant.id).await?;
    if card.owner != user
        || card.revision != grant.revision
        || matches!(card.selection.0, Selection::Scene { .. })
    {
        return Err(ApiError::Forbidden);
    }
    if card.selection.album() != card.album_id {
        return Err(ApiError::NotFound("album"));
    }
    Ok(card)
}

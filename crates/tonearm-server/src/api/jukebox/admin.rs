//! Administrative access is separate from playback and reader authorization.
//! Only the card owner's catalogue can be used to reassign a card.
use super::{
    ApiError, ApiResult, AppState, Deserialize, Json, Path, Principal, Scope, State, StatusCode,
    Value,
    cards::{self, Card},
    json, label, login, now_ms, print,
    selection::{self, Selection},
};
use axum::extract::Query;

fn admin(p: &Principal) -> ApiResult<()> {
    login(p)?;
    p.require(Scope::Admin)
}

pub(super) async fn card(s: &AppState, id: &str) -> ApiResult<Card> {
    sqlx::query_as("SELECT * FROM music_cards WHERE id=?")
        .bind(cards::parse(id)?)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound("music card"))
}

#[derive(sqlx::FromRow)]
struct Entry {
    #[sqlx(flatten)]
    card: Card,
    username: String,
    shared: bool,
    updated_at: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Search {
    q: String,
    offset: u32,
}

const PAGE: u16 = 24;

fn page(mut items: Vec<Value>, offset: u32) -> Json<Value> {
    let next = (items.len() > usize::from(PAGE)).then_some(offset as usize + usize::from(PAGE));
    items.truncate(usize::from(PAGE));
    Json(json!({"items":items, "next":next}))
}

#[utoipa::path(get,path="/jukebox/admin/cards",params(("q"=Option<String>,Query),("offset"=Option<u32>,Query)),tag="jukebox",responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn list(
    State(s): State<AppState>,
    p: Principal,
    Query(search): Query<Search>,
) -> ApiResult<Json<Value>> {
    admin(&p)?;
    let rows = sqlx::query_as::<_, Entry>(
        "SELECT c.*,u.username FROM music_cards c JOIN users u ON u.id=c.owner
         WHERE instr(lower(c.label||' '||u.username||' '||json_extract(c.selection,'$.type')||' '||c.id),lower(?))
         ORDER BY c.updated_at DESC,c.id LIMIT ? OFFSET ?",
    )
    .bind(search.q.trim().strip_prefix("tonearm://card/").unwrap_or(search.q.trim()))
    .bind(i64::from(PAGE + 1))
    .bind(search.offset)
    .fetch_all(&s.db)
    .await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let c = row.card;
        let info = match c.info(&s).await {
            Ok(info) => Some(info),
            Err(ApiError::NotFound(_) | ApiError::Conflict(_)) => None,
            Err(e) => return Err(e),
        };
        items.push(json!({"id":c.id,"revision":c.revision,"ownerId":c.owner,
            "username":row.username,"label":c.label,"shared":row.shared,"updatedAt":row.updated_at,
            "selection":c.selection.0,"info":info}));
    }
    Ok(page(items, search.offset))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Album,
    Playlist,
    Station,
    Scene,
}

#[derive(Deserialize)]
pub struct Options {
    kind: Kind,
    #[serde(default)]
    q: String,
    #[serde(default)]
    offset: u32,
}

#[utoipa::path(get,path="/jukebox/admin/cards/{id}/choices",params(("id"=String,Path),("kind"=String,Query),("q"=Option<String>,Query),("offset"=Option<u32>,Query)),tag="jukebox",responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn choices(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Query(Options { kind, q, offset }): Query<Options>,
) -> ApiResult<Json<Value>> {
    admin(&p)?;
    let owner = card(&s, &id).await?.owner;
    let q = q.trim();
    let limit = i64::from(PAGE + 1);
    let items = match kind {
        Kind::Album => sqlx::query_as::<_,(i64,String,String)>(
            "SELECT id,title,artist_name FROM album_summaries WHERE track_count>0
             AND instr(lower(title||' '||artist_name),lower(?))
             ORDER BY title COLLATE NOCASE,artist_name,id LIMIT ? OFFSET ?")
            .bind(q).bind(limit).bind(offset).fetch_all(&s.db).await?
            .into_iter().map(|(id,title,artist)|json!({"selection":Selection::Album{id},"title":title,"subtitle":artist})).collect(),
        Kind::Playlist | Kind::Station => {
            let query = if matches!(kind,Kind::Playlist) {
                "SELECT id,name FROM playlist_summaries WHERE user_id=? AND instr(lower(name),lower(?))
                 ORDER BY name COLLATE NOCASE,id LIMIT ? OFFSET ?"
            } else {
                "SELECT id,name FROM radio_stations WHERE user_id=? AND instr(lower(name),lower(?))
                 ORDER BY name COLLATE NOCASE,id LIMIT ? OFFSET ?"
            };
            sqlx::query_as::<_,(String,String)>(query).bind(owner).bind(q).bind(limit).bind(offset)
                .fetch_all(&s.db).await?.into_iter().map(|(id,title)| {
                    let selection = if matches!(kind,Kind::Playlist) {Selection::Playlist{id}} else {Selection::Station{id}};
                    json!({"selection":selection,"title":title})
                }).collect()
        }
        Kind::Scene => {
            let query = q.to_lowercase();
            selection::scenes(&s,owner).await?.into_iter()
                .filter(|scene|scene.name.to_lowercase().contains(&query))
                .skip(offset as usize).take(usize::from(PAGE+1))
                .map(|sc|json!({"selection":Selection::Scene{id:sc.id},"title":sc.name})).collect()
        }
    };
    Ok(page(items, offset))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    revision: i64,
    label: String,
    shared: bool,
    /// Omit to keep the current assignment, including an unavailable one.
    selection: Option<Selection>,
}

#[utoipa::path(put,path="/jukebox/admin/cards/{id}",params(("id"=String,Path)),tag="jukebox",request_body=Value,responses((status=204),(status=409)),security(("bearer"=[]),("cookie"=[])))]
pub async fn edit(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(change): Json<Edit>,
) -> ApiResult<StatusCode> {
    admin(&p)?;
    let current = card(&s, &id).await?;
    if current.revision != change.revision {
        return Err(cards::changed());
    }
    if let Some(selection) = change.selection {
        let draft = cards::Draft {
            label: Some(change.label),
            shared: change.shared,
            selection,
            revision: Some(change.revision),
        };
        let _ = cards::save(&s, current.owner, Some(current.id), draft).await?;
    } else {
        // Do not rebind a lost album to a recycled SQLite rowid on rename.
        let result = sqlx::query(
            "UPDATE music_cards SET label=?, shared=?, revision=revision+1, updated_at=?
                                  WHERE id=? AND owner=? AND revision=?",
        )
        .bind(label(&change.label)?)
        .bind(change.shared)
        .bind(now_ms())
        .bind(current.id)
        .bind(current.owner)
        .bind(change.revision)
        .execute(&s.db)
        .await?;
        if result.rows_affected() == 0 {
            return Err(cards::changed());
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Version {
    revision: i64,
}

#[utoipa::path(delete,path="/jukebox/admin/cards/{id}",params(("id"=String,Path),("revision"=i64,Query)),tag="jukebox",responses((status=204),(status=409)),security(("bearer"=[]),("cookie"=[])))]
pub async fn revoke(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Query(version): Query<Version>,
) -> ApiResult<StatusCode> {
    admin(&p)?;
    if sqlx::query("DELETE FROM music_cards WHERE id=? AND revision=?")
        .bind(cards::parse(&id)?)
        .bind(version.revision)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(cards::changed());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post,path="/jukebox/admin/print",tag="jukebox",request_body=Value,responses((status=200,body=Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn reprint(
    State(s): State<AppState>,
    p: Principal,
    Json(job): Json<print::Job>,
) -> ApiResult<Json<Value>> {
    admin(&p)?;
    print::render_job(s, print::Access::Admin, job).await
}

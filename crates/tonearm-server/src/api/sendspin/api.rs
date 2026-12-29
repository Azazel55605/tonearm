use super::{Member, Service, digest, key, random};
use crate::{
    AppState,
    api::{cast_media, library, mixes},
    auth::{Principal, Role, Scope},
    error::{ApiError, ApiResult},
};
use axum::{
    Json,
    extract::{Path, Request, State},
    http::header,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tonearm_core::sound::Crossfade;
use utoipa::ToSchema;

#[cfg(test)]
mod tests;

fn account(p: &Principal) -> ApiResult<i64> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)?;
    p.session_id.ok_or(ApiError::Forbidden)?;
    Ok(p.user_id)
}
fn name(value: &str) -> ApiResult<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 64 || value.chars().any(char::is_control) {
        return Err(ApiError::BadRequest(
            "Enter a name of 1–64 characters.".into(),
        ));
    }
    Ok(value.into())
}
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Directory {
    server_id: String,
    players: Vec<Player>,
    pending: Vec<Pending>,
}
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct Player {
    #[serde(flatten)]
    member: Member,
    online: bool,
    fallback: bool,
}
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct Pending {
    client_id: String,
    name: String,
}

#[utoipa::path(get,path="/sendspin",tag="sendspin",responses((status=200,body=Directory)),security(("bearer"=[]),("cookie"=[])))]
pub async fn directory(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Directory>> {
    let ss = &s.sendspin;
    let rows: Vec<Member> =
        sqlx::query_as("SELECT * FROM sendspin_players WHERE owner=? ORDER BY name,id")
            .bind(account(&p)?)
            .fetch_all(&s.db)
            .await?;
    let net = ss.lock();
    let players = rows
        .into_iter()
        .map(|member| {
            let live = net.players.get(&member.id);
            Player {
                online: live.is_some(),
                fallback: live.is_some_and(|p| p.fallback),
                member,
            }
        })
        .collect();
    let pending = if p.role == Role::Admin {
        net.pending
            .iter()
            .map(|(id, (name, _))| Pending {
                client_id: id.clone(),
                name: name.clone(),
            })
            .collect()
    } else {
        vec![]
    };
    Ok(Json(Directory {
        players,
        pending,
        server_id: ss.identity.public_base64(),
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Code,
    /// Activated by the native receiver after it generates its static key.
    Native {
        client_id: String,
    },
    Approve {
        client_id: String,
        name: String,
    },
    Rename {
        id: String,
        name: String,
    },
    Level {
        id: String,
        volume: u8,
        muted: bool,
        delay_ms: i64,
    },
    Join {
        id: String,
        group_id: String,
    },
    Separate {
        id: String,
    },
    RenameGroup {
        group_id: String,
        name: String,
    },
    Crossfade {
        group_id: String,
        crossfade: Crossfade,
    },
    Forget {
        id: String,
    },
}
#[derive(Debug, Serialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResultBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_in: Option<u32>,
}
#[derive(Debug, Deserialize, ToSchema)]
pub struct Pair {
    code: String,
    name: String,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct Credential {
    id: String,
    token: String,
}

fn unavailable() -> ApiError {
    ApiError::NotFound("Sendspin player or group")
}
fn grant(ss: &Service, user: i64) -> ApiResult<ResultBody> {
    const DIGITS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let code: String = random::<10>()?
        .iter()
        .map(|n| char::from(DIGITS[usize::from(n & 31)]))
        .collect();
    let mut net = ss.lock();
    net.codes.retain(|_, (id, _)| *id != user);
    net.codes.insert(
        code.clone(),
        (user, Instant::now() + Duration::from_secs(300)),
    );
    Ok(ResultBody {
        code: Some(code),
        expires_in: Some(300),
    })
}
fn redeem(ss: &Service, code: &str) -> ApiResult<i64> {
    let mut net = ss.lock();
    net.attempts
        .retain(|t| t.elapsed() < Duration::from_secs(60));
    if net.attempts.len() >= 60 {
        return Err(ApiError::TooManyRequests);
    }
    let code = code.trim().replace([' ', '-'], "").to_ascii_uppercase();
    if let Some((id, end)) = net.codes.remove(&code)
        && Instant::now() < end
    {
        return Ok(id);
    }
    net.attempts.push(Instant::now());
    Err(ApiError::BadRequest(
        "That code is invalid or has expired.".into(),
    ))
}
async fn insert(
    ss: &Service,
    user: i64,
    kind: &str,
    credential: &str,
    display: &str,
) -> ApiResult<String> {
    let id = key()?;
    let changed = sqlx::query(
        "INSERT INTO sendspin_players(id,owner,name,kind,credential,group_id,group_name)
         VALUES(?,?,?,?,?,?,?) ON CONFLICT(credential) DO NOTHING",
    )
    .bind(&id)
    .bind(user)
    .bind(display)
    .bind(kind)
    .bind(credential)
    .bind(format!("spin-{}", key()?))
    .bind(display)
    .execute(&ss.db)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(ApiError::Conflict("This player is already paired.".into()));
    }
    ss.lock()
        .enrolments
        .retain(|_, (_, id, _)| id != credential);
    Ok(id)
}
/// The name and code arrive inside the authenticated Noise session, so only
/// the holder of this static client key can enrol it.
pub(super) async fn enrol(ss: &Service, client: &str, code: &str, display: &str) -> ApiResult<()> {
    let _edit = ss.edit.lock().await;
    let display = name(display)?;
    let (owner, expected, end) = ss
        .lock()
        .enrolments
        .remove(code)
        .ok_or(ApiError::Forbidden)?;
    if client != expected || end <= Instant::now() {
        return Err(ApiError::Forbidden);
    }
    insert(ss, owner, "sendspin", client, &display).await?;
    Ok(())
}
#[utoipa::path(post,path="/sendspin/pair",tag="sendspin",request_body=Pair,responses((status=200,body=Credential)))]
pub async fn pair(
    State(s): State<AppState>,
    Json(body): Json<Pair>,
) -> ApiResult<impl IntoResponse> {
    let ss = &s.sendspin;
    let display = name(&body.name)?;
    let owner = redeem(ss, &body.code)?;
    let token = key()?;
    let id = insert(ss, owner, "browser", &digest(&token), &display).await?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Credential { id, token }),
    ))
}

#[utoipa::path(post,path="/sendspin",tag="sendspin",request_body=Action,responses((status=200,body=ResultBody)),security(("bearer"=[]),("cookie"=[])))]
pub async fn action(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<Action>,
) -> ApiResult<Json<ResultBody>> {
    let user = account(&p)?;
    let ss = &s.sendspin;
    let _edit = ss.edit.lock().await;
    match body {
        Action::Code => return grant(ss, user).map(Json),
        Action::Native { client_id } => {
            if client_id.len() != 43
                || !client_id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return Err(ApiError::BadRequest("Invalid Sendspin identity.".into()));
            }
            if sqlx::query_scalar::<_, i64>("SELECT owner FROM sendspin_players WHERE credential=?")
                .bind(&client_id)
                .fetch_optional(&ss.db)
                .await?
                .is_some()
            {
                return Ok(Json(ResultBody::default()));
            }
            let mut net = ss.lock();
            if net.enrolments.len() >= 256 {
                return Err(ApiError::TooManyRequests);
            }
            let nonce = key()?[..12].to_owned();
            net.enrolments.insert(
                nonce.clone(),
                (user, client_id, Instant::now() + Duration::from_secs(300)),
            );
            return Ok(Json(ResultBody {
                code: Some(nonce),
                expires_in: Some(300),
            }));
        }
        Action::Approve {
            client_id,
            name: label,
        } => {
            if p.role != Role::Admin {
                return Err(ApiError::Forbidden);
            }
            if !ss.lock().pending.contains_key(&client_id) {
                return Err(unavailable());
            }
            insert(ss, user, "sendspin", &client_id, &name(&label)?).await?;
            ss.lock().pending.remove(&client_id);
        }
        Action::Forget { id } => {
            let changed = sqlx::query("DELETE FROM sendspin_players WHERE owner=? AND id=?")
                .bind(user)
                .bind(&id)
                .execute(&ss.db)
                .await?;
            if changed.rows_affected() == 0 {
                return Err(unavailable());
            }
            ss.lock().detach(ss, &id);
        }
        Action::Crossfade {
            group_id,
            crossfade,
        } => {
            set_crossfade(ss, user, &group_id, crossfade).await?;
        }
        Action::RenameGroup {
            group_id,
            name: label,
        } => {
            let label = name(&label)?;
            let changed = sqlx::query(
                "UPDATE sendspin_players SET group_name=? WHERE owner=? AND group_id=?",
            )
            .bind(&label)
            .bind(user)
            .bind(&group_id)
            .execute(&ss.db)
            .await?;
            if changed.rows_affected() == 0 {
                return Err(unavailable());
            }
            let mut net = ss.lock();
            if let Some(g) = net.groups.get_mut(&group_id) {
                g.name.clone_from(&label);
            }
            for live in net
                .players
                .values_mut()
                .filter(|v| v.member.group_id == group_id)
            {
                live.member.group_name.clone_from(&label);
            }
        }
        change => update(ss, user, change).await?,
    }
    Ok(Json(ResultBody::default()))
}
async fn set_crossfade(
    ss: &Arc<Service>,
    user: i64,
    group_id: &str,
    crossfade: Crossfade,
) -> ApiResult<()> {
    mixes::validate(crossfade)?;
    let changed =
        sqlx::query("UPDATE sendspin_players SET crossfade=? WHERE owner=? AND group_id=?")
            .bind(sqlx::types::Json(crossfade))
            .bind(user)
            .bind(group_id)
            .execute(&ss.db)
            .await?;
    if changed.rows_affected() == 0 {
        return Err(unavailable());
    }
    let mut net = ss.lock();
    for live in net
        .players
        .values_mut()
        .filter(|p| p.member.group_id == group_id && p.member.owner == user)
    {
        live.member.crossfade = crossfade;
    }
    net.refresh_group(ss, group_id);
    Ok(())
}

async fn update(ss: &Arc<Service>, user: i64, change: Action) -> ApiResult<()> {
    let id = match &change {
        Action::Rename { id, .. }
        | Action::Level { id, .. }
        | Action::Join { id, .. }
        | Action::Separate { id } => id.clone(),
        _ => return Err(unavailable()),
    };
    let mut m: Member = sqlx::query_as("SELECT * FROM sendspin_players WHERE id=? AND owner=?")
        .bind(&id)
        .bind(user)
        .fetch_optional(&ss.db)
        .await?
        .ok_or_else(unavailable)?;
    let previous = m.group_id.clone();
    match change {
        Action::Rename { name: label, .. } => {
            let new_name = name(&label)?;
            if m.group_name == m.name && !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM sendspin_players WHERE owner=? AND group_id=? AND id<>?)",
            )
            .bind(user)
            .bind(&m.group_id)
            .bind(&m.id)
            .fetch_one(&ss.db)
            .await? {
                m.group_name.clone_from(&new_name);
            }
            m.name = new_name;
        }
        Action::Level {
            volume,
            muted,
            delay_ms,
            ..
        } => {
            if volume > 100 || !(-500..=500).contains(&delay_ms) {
                return Err(ApiError::BadRequest(
                    "Choose a level of 0–100 and delay of −500 to 500 ms.".into(),
                ));
            }
            m.volume = i64::from(volume);
            m.muted = muted;
            m.delay_ms = delay_ms;
        }
        Action::Join { group_id, .. } => {
            let target: Member = sqlx::query_as(
                "SELECT * FROM sendspin_players WHERE group_id=? AND owner=? LIMIT 1",
            )
            .bind(&group_id)
            .bind(user)
            .fetch_optional(&ss.db)
            .await?
            .ok_or_else(unavailable)?;
            m.group_id = group_id;
            m.group_name = target.group_name;
            m.crossfade = target.crossfade;
        }
        Action::Separate { .. } => {
            m.group_id = format!("spin-{}", key()?);
            m.group_name.clone_from(&m.name);
            m.crossfade = Crossfade::default();
        }
        _ => return Err(unavailable()),
    }
    sqlx::query(
        "UPDATE sendspin_players SET name=?,group_id=?,group_name=?,volume=?,muted=?,delay_ms=?,crossfade=?
         WHERE id=? AND owner=?",
    )
    .bind(&m.name)
    .bind(&m.group_id)
    .bind(&m.group_name)
    .bind(m.volume)
    .bind(m.muted)
    .bind(m.delay_ms)
    .bind(sqlx::types::Json(m.crossfade))
    .bind(&id)
    .bind(user)
    .execute(&ss.db)
    .await?;
    let mut net = ss.lock();
    if net.players.contains_key(&id) {
        net.attach(&m)?;
        let current = m.group_id.clone();
        if let Some(live) = net.players.get_mut(&id) {
            live.member = m;
        }
        if previous != current {
            net.refresh_group(ss, &previous);
            net.refresh_group(ss, &current);
        }
    }
    Ok(())
}

/// A short-lived per-socket capability covers only the announced track.
/// No account credentials, file paths or general-purpose library access.
pub(crate) async fn media(
    State(s): State<AppState>,
    Path((ticket, track, kind)): Path<(String, i64, String)>,
    req: Request,
) -> ApiResult<Response> {
    let (meta, fallback) = {
        let net = s.sendspin.lock();
        let live = net
            .players
            .values()
            .find(|p| p.ticket == ticket && p.member.kind == "browser")
            .ok_or(ApiError::Unauthorized)?;
        let group = net
            .groups
            .get(&live.member.group_id)
            .ok_or_else(unavailable)?;
        (
            group
                .track
                .clone()
                .filter(|m| m.id == track)
                .ok_or_else(unavailable)?,
            live.fallback,
        )
    };
    let mut res = match kind.as_str() {
        "cover" => {
            let hash = meta.hash.as_deref().ok_or(ApiError::NotFound("cover"))?;
            (
                [(header::CONTENT_TYPE, "image/jpeg")],
                s.artwork.read(hash, Some(1024)).await?,
            )
                .into_response()
        }
        "lyrics" => Json(library::track_lyrics(&s.db, &s.enrichment, track).await?).into_response(),
        "audio" if fallback => cast_media::kiosk_file(&s, track, req).await?,
        _ => return Err(ApiError::Forbidden),
    };
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(res)
}

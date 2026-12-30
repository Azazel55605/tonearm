//! Home Assistant gets one sanitized snapshot for all selected entities.
//! Only explicitly approved card revisions may replace a queue.
use super::{
    ApiError, ApiResult, AppState, Deserialize, HeaderMap, Json, State, Target, Value, bad, json,
    output,
    pairing::{Grant, Policy, authenticate},
    selection,
};
use futures_util::{StreamExt, stream};
use tonearm_cast::{Command, Repeat, Snapshot};
use tonearm_core::scenes::Scene;

async fn metadata(s: &AppState, snap: &Snapshot) -> ApiResult<Option<Value>> {
    let Some(id) = snap.queue.get(snap.index) else {
        return Ok(None);
    };
    let row = sqlx::query_as::<_, (String, String, String, i64)>(
        "SELECT title,artist,album,duration_ms FROM listening_tracks WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await?;
    Ok(row.map(|(title,artist,album,duration)|json!({"title":title,"artist":artist,"album":album,"durationMs":duration})))
}

fn controls(g: &Grant, snap: &Snapshot) -> Vec<&'static str> {
    let mut list = Vec::new();
    if g.transport && !snap.queue.is_empty() {
        list.extend([
            "play", "pause", "stop", "next", "previous", "seek", "shuffle", "repeat",
        ]);
    }
    if g.volume && (matches!(g.output, Target::Cast { .. }) || output::spin(&g.output)) {
        if snap.volume.is_some() {
            list.push("volume");
        }
        if snap.muted.is_some() {
            list.push("mute");
        }
    }
    list
}

async fn observe(s: &AppState, user: i64, g: &Grant, scenes: &[Scene]) -> ApiResult<Value> {
    let id = output::key(&g.output);
    let Ok((ep, snap)) = output::resolve(s, user, g.output.clone()).await else {
        return Ok(json!({"id":id,"available":false}));
    };
    let allowed: Vec<_> = scenes
        .iter()
        .filter(|sc| {
            g.scenes.contains(&sc.id) && output::supports(s, user, &ep.target, &snap, sc, true)
        })
        .map(|sc| json!({"id":sc.id,"name":sc.name}))
        .collect();
    let cards = if g.cards.is_empty() {
        vec![]
    } else {
        let labels: Vec<(String, String)> = sqlx::query_as(
            "SELECT c.id,c.label FROM music_cards c JOIN json_each(?) j
            ON c.id=json_extract(j.value,'$.id')
                AND c.revision=json_extract(j.value,'$.revision')
            WHERE c.owner=? AND (c.album_id IS NOT NULL
                OR json_extract(c.selection,'$.type')!='album')",
        )
        .bind(sqlx::types::Json(&g.cards))
        .bind(user)
        .fetch_all(&s.db)
        .await?;
        labels
            .into_iter()
            .map(|(id, name)| json!({"id":id,"name":name}))
            .collect()
    };
    let mut view = json!({
        "id": id, "name": ep.name, "available": true,
        "sessionId": snap.session_id, "revision": snap.revision,
        "state": snap.state, "controls": controls(g, &snap),
        "scenes": allowed, "cards": cards,
    });
    if g.metadata {
        view["track"] = json!(metadata(s, &snap).await?);
        view["positionMs"] = json!(snap.position_ms);
    }
    if g.transport {
        view["shuffle"] = json!(snap.shuffle);
        view["repeat"] = json!(snap.repeat);
    }
    if g.volume {
        view["volume"] = json!(snap.volume);
        view["muted"] = json!(snap.muted);
    }
    Ok(view)
}

#[utoipa::path(get,path="/home-assistant",tag="jukebox",responses((status=200,body=Value)),security(("bearer"=[])))]
pub async fn snapshot(State(s): State<AppState>, h: HeaderMap) -> ApiResult<Json<Value>> {
    let pair = authenticate(&s, &h, "tah_").await?;
    let Policy::HomeAssistant { name, outputs } = pair.policy.0 else {
        return Err(ApiError::Forbidden);
    };
    let scenes = selection::scenes(&s, pair.owner).await?;
    let tasks = outputs
        .iter()
        .map(|g| observe(&s, pair.owner, g, &scenes))
        .collect::<Vec<_>>();
    let views = stream::iter(tasks)
        .buffered(8)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .collect::<ApiResult<Vec<_>>>()?;
    let server: String = sqlx::query_scalar("SELECT instance FROM download_revision")
        .fetch_one(&s.db)
        .await?;
    Ok(Json(
        json!({"id":pair.id,"server":server,"name":name,"outputs":views}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Control {
    output: String,
    session_id: String,
    revision: u64,
    action: Action,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek { position_ms: u32 },
    Volume { level: u8 },
    Mute { muted: bool },
    Shuffle { enabled: bool },
    Repeat { mode: Repeat },
    Scene { id: String },
    Card { id: String },
}

impl Action {
    fn command(self) -> ApiResult<(&'static str, Command)> {
        Ok(match self {
            Self::Play => ("play", Command::Play),
            Self::Pause => ("pause", Command::Pause),
            Self::Stop => ("stop", Command::Stop),
            Self::Next => ("next", Command::Next),
            Self::Previous => ("previous", Command::Previous),
            Self::Seek { position_ms } => (
                "seek",
                Command::Seek {
                    position_ms: position_ms.into(),
                },
            ),
            Self::Volume { level } if level <= 100 => ("volume", Command::Volume { level }),
            Self::Mute { muted } => ("mute", Command::Mute { muted }),
            Self::Shuffle { enabled } => ("shuffle", Command::Shuffle { enabled }),
            Self::Repeat { mode } => ("repeat", Command::Repeat { mode }),
            _ => return Err(bad("Choose a supported action and value.")),
        })
    }
}

#[utoipa::path(post,path="/home-assistant",tag="jukebox",request_body=Value,responses((status=204),(status=409)),security(("bearer"=[])))]
pub async fn control(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(req): Json<Control>,
) -> ApiResult<axum::http::StatusCode> {
    let pair = authenticate(&s, &h, "tah_").await?;
    let Policy::HomeAssistant { outputs, .. } = pair.policy.0 else {
        return Err(ApiError::Forbidden);
    };
    let g = outputs
        .iter()
        .find(|g| output::key(&g.output) == req.output)
        .ok_or(ApiError::Forbidden)?;
    let (ep, snap) = output::resolve(&s, pair.owner, g.output.clone()).await?;
    if req.session_id != snap.session_id || req.revision != snap.revision {
        return Err(ApiError::Conflict(
            "Playback changed. Refresh the player.".into(),
        ));
    }
    if let Action::Card { id } = req.action {
        let grant = g
            .cards
            .iter()
            .find(|c| c.id == id)
            .ok_or(ApiError::Forbidden)?;
        let card = super::cards::approved(&s, pair.owner, grant).await?;
        let play = card
            .selection
            .resolve(&s, pair.owner, output::spin(&ep.target))
            .await?;
        super::cards::approved(&s, pair.owner, grant).await?;
        output::play(&s, pair.owner, &ep, &snap, play, true, true).await?;
    } else if let Action::Scene { id } = req.action {
        if !g.scenes.contains(&id) {
            return Err(ApiError::Forbidden);
        }
        let scene = selection::scene(&s, pair.owner, &id).await?;
        output::activate(&s, pair.owner, &ep, &snap, &scene, true).await?;
    } else {
        let (name, cmd) = req.action.command()?;
        if !controls(g, &snap).contains(&name) {
            return Err(ApiError::Forbidden);
        }
        ep.control(&s, pair.owner, &snap, cmd, true).await?;
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

//! All remote operations use the existing revision-checked room transport.
//! A paired device can never move to a replacement group or a fallback output.
use super::{ApiError, ApiResult, AppState, Endpoint, Target, selection::Playback};
use tonearm_cast::{
    Command, Snapshot,
    connect::{Action, Request, is_sendspin},
};
use tonearm_core::scenes::{Scene, Target as Route, Transport};

pub(super) fn spin(target: &Target) -> bool {
    matches!(target,Target::Connect{player} if is_sendspin(player))
}

pub(super) fn key(target: &Target) -> String {
    match target {
        Target::Cast { device } => format!("cast-{device}"),
        Target::Connect { player } => format!("connect-{player}"),
    }
}

pub(super) async fn resolve(
    s: &AppState,
    user: i64,
    target: Target,
) -> ApiResult<(Endpoint, Snapshot)> {
    if let Target::Cast { device } = target {
        crate::api::casting::automation_ready(s, device).await?;
    }
    let (ep, snap) = Endpoint::resolve(s, user, target.clone()).await?;
    if ep.target != target {
        return Err(ApiError::Conflict(
            "The receiver group changed. Choose its coordinator.".into(),
        ));
    }
    Ok((ep, snap))
}

pub(super) fn supports(
    s: &AppState,
    user: i64,
    target: &Target,
    snap: &Snapshot,
    scene: &Scene,
    mine: bool,
) -> bool {
    if let Target::Connect { player } = target
        && !is_sendspin(player)
    {
        return mine
            && s.connect.owned(user, player)
            && snap.connect.as_ref().is_some_and(|d| d.scenes)
            && matches!(scene.target, Route::Current | Route::Local);
    }
    // A receiver scene is an explicit transport/volume patch. Fail closed
    // instead of silently ignoring any DSP, mapping or safety condition.
    (scene.target == Route::Current
        || matches!(
            (target, scene.target),
            (Target::Cast { .. }, Route::Receiver) | (Target::Connect { .. }, Route::Player)
        ))
        && scene.crossfade.is_none()
        && scene.crossfeed.is_none()
        && scene.normalization.is_none()
        && scene.ceiling.is_none()
        && scene.ambient.is_none()
        && scene.lighting.is_none()
        && scene.eq.is_none()
        && scene.timer.is_none()
        && (scene.transport.is_some() || scene.volume.is_some())
        && (scene.volume.is_none() || snap.volume.is_some())
}

pub(super) async fn play(
    s: &AppState,
    user: i64,
    ep: &Endpoint,
    snap: &Snapshot,
    playback: Playback,
    pause: bool,
    mine: bool,
) -> ApiResult<()> {
    let cmd = match playback {
        Playback::Tracks(ids) => Command::Load { ids, index: 0 },
        Playback::Radio(station) => Command::Radio { station },
        Playback::Scene(scene) => {
            return activate(s, user, ep, snap, &scene, mine).await;
        }
    };
    ep.control(s, user, snap, cmd, pause).await?;
    Ok(())
}

pub(super) async fn activate(
    s: &AppState,
    user: i64,
    ep: &Endpoint,
    snap: &Snapshot,
    scene: &Scene,
    mine: bool,
) -> ApiResult<()> {
    if !supports(s, user, &ep.target, snap, scene, mine) {
        return Err(ApiError::Conflict(
            "This scene cannot run on the chosen output.".into(),
        ));
    }
    if let Target::Connect { player } = &ep.target
        && !is_sendspin(player)
    {
        let definition =
            serde_json::to_string(scene).map_err(|e| ApiError::Internal(e.to_string()))?;
        s.connect
            .dispatch(
                user,
                player,
                Request {
                    session_id: Some(snap.session_id.clone()),
                    revision: Some(snap.revision),
                    action: Action::Scene { definition },
                },
            )
            .await?;
        return Ok(());
    }
    if scene.transport.is_some() && snap.queue.is_empty() {
        return Err(ApiError::Conflict(
            "Load a queue before running this scene.".into(),
        ));
    }
    let next;
    let before = if let Some(level) = scene.volume {
        next = ep
            .control(s, user, snap, Command::Volume { level }, true)
            .await?;
        &next
    } else {
        snap
    };
    if let Some(t) = scene.transport {
        let command = match t {
            Transport::Play => Command::Play,
            Transport::Pause => Command::Pause,
        };
        ep.control(s, user, before, command, true).await?;
    }
    Ok(())
}
/// Signed-in output picker. Include live Connect players, Sendspin groups
/// and saved cast receivers. A fresh grant always rechecks availability.
#[utoipa::path(get,path="/jukebox/outputs",tag="jukebox",responses((status=200,body=serde_json::Value)),security(("bearer"=[]),("cookie"=[])))]
pub async fn directory(
    super::State(s): super::State<AppState>,
    p: super::Principal,
) -> ApiResult<super::Json<super::Value>> {
    use crate::api::{
        casting::{self, ReceiverStatus},
        connect,
    };
    use serde_json::json;
    let user = super::login(&p)?;
    let me = connect::player_id(&s, &p).await?;
    let scenes = super::selection::scenes(&s, user).await?;
    let choices = |output: &Target, snap: &Snapshot| {
        scenes
            .iter()
            .filter(|sc| supports(&s, user, output, snap, sc, true))
            .map(|sc| json!({"id":sc.id,"name":sc.name}))
            .collect::<Vec<_>>()
    };
    let mut list = Vec::new();
    for player in connect::players(&s, user, &me) {
        if let Ok((_, snap)) = s.connect.observe(user, &player.id) {
            let output = Target::Connect { player: player.id };
            list.push(json!({"output":output,"name":player.name,"available":true,"here":player.here,"mine":player.mine,
                "kind":if spin(&output){"group"}else{"connect"},"volume":snap.volume.is_some() && spin(&output),
                "scenes":choices(&output,&snap)}));
        }
    }
    for saved in casting::devices(super::State(s.clone()), p).await?.0 {
        let output = Target::Cast { device: saved.id };
        let snap = s.casting.snapshot(saved.id).unwrap_or_default();
        let available = matches!(
            saved.status,
            ReceiverStatus::Available | ReceiverStatus::Playing
        );
        list.push(json!({"output":output,"name":saved.device.name,"kind":"cast","available":available,"status":saved.status,
            "here":false,"mine":false,"volume":snap.volume.is_some(),"scenes":choices(&output,&snap)}));
    }
    Ok(super::Json(json!(list)))
}

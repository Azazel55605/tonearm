//! Only the leader edits the listening queue. Select a winner once, at
//! the preload boundary, and insert it before the ordinary upcoming tracks.
use super::{
    ApiError, ApiResult, AppState, Command, Data, ListeningAction, Room, Snapshot, Song, Transport,
    casting, now_ms, requests, sync,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tonearm_cast::{
    Control, Repeat,
    connect::{Action as Operation, Request},
};
use utoipa::ToSchema;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Target {
    Connect { player: String },
    Cast { device: i64 },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::api) struct Endpoint {
    pub target: Target,
    pub name: String,
    #[serde(skip)]
    session: String,
    pub timed: bool,
}

fn changed() -> ApiError {
    ApiError::Conflict("The player or group changed. Reconnect this output.".into())
}

impl Endpoint {
    pub async fn resolve(s: &AppState, user: i64, target: Target) -> ApiResult<(Self, Snapshot)> {
        let (target, name, snapshot) = match target {
            Target::Connect { ref player } => {
                let (name, snap) = s.connect.observe(user, player)?;
                (target, name, snap)
            }
            Target::Cast { device } => {
                let (device, name, host) = casting::room_host(s, device).await?;
                (Target::Cast { device }, name, host.snapshot())
            }
        };
        let timed = snapshot.connect.as_ref().is_some_and(|d| d.timed_play);
        Ok((
            Self {
                target,
                name,
                session: snapshot.session_id.clone(),
                timed,
            },
            snapshot,
        ))
    }
    pub async fn read(&self, s: &AppState, user: i64) -> ApiResult<Snapshot> {
        let (current, snap) = Self::resolve(s, user, self.target.clone()).await?;
        if self.target != current.target || self.session != current.session {
            return Err(changed());
        }
        Ok(snap)
    }
    pub async fn control(
        &self,
        s: &AppState,
        user: i64,
        before: &Snapshot,
        command: Command,
        pause_history: bool,
    ) -> ApiResult<Snapshot> {
        if self.session != before.session_id {
            return Err(changed());
        }
        let control = Control {
            session_id: Some(self.session.clone()),
            revision: Some(before.revision),
            command,
            pause_history,
        };
        match &self.target {
            Target::Connect { player } => {
                s.connect
                    .dispatch(user, player, Request::transport(control))
                    .await
            }
            Target::Cast { device } => {
                let (id, _, host) = casting::room_host(s, *device).await?;
                if id != *device {
                    return Err(changed());
                }
                host.control_for(control, Some(user))
                    .await
                    .map_err(ApiError::Conflict)
            }
        }
    }
    pub async fn native(
        &self,
        s: &AppState,
        user: i64,
        before: &Snapshot,
        action: Operation,
    ) -> ApiResult<Snapshot> {
        let Target::Connect { player } = &self.target else {
            return Err(changed());
        };
        if self.session != before.session_id {
            return Err(changed());
        }
        s.connect
            .deliver(
                user,
                player,
                Request {
                    session_id: Some(self.session.clone()),
                    revision: Some(before.revision),
                    action,
                },
                true,
            )
            .await
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Status {
    pub state: Transport,
    pub current: Option<Song>,
    pub position_ms: u64,
    pub observed_at: i64,
    /// Only followers need the upcoming ID. Do not send the host's queue to guests.
    #[serde(skip)]
    pub next: Option<i64>,
    #[serde(skip)]
    ends: Option<u64>,
}

pub(super) async fn status(
    s: &AppState,
    snap: &Snapshot,
    cached: Option<Status>,
) -> ApiResult<Status> {
    let current = if snap.state == Transport::Stopped {
        None
    } else {
        let id = snap.queue.get(snap.index).copied().ok_or_else(changed)?;
        if let Some(song) = cached.and_then(|v| v.current).filter(|v| v.id == id) {
            Some(song)
        } else {
            Some(requests::song(s, id).await.map_err(|e| match e {
                ApiError::NotFound(_) => ApiError::Conflict(
                    "Choose a track from the server library for shared listening.".into(),
                ),
                other => other,
            })?)
        }
    };
    let next = match snap.repeat {
        Repeat::One => snap.queue.get(snap.index),
        Repeat::All if snap.index.saturating_add(1) == snap.queue.len() => snap.queue.first(),
        _ => snap.queue.get(snap.index.saturating_add(1)),
    }
    .copied()
    .filter(|id| *id > 0 && !tonearm_core::is_provider_id(*id));
    Ok(Status {
        state: snap.state,
        current,
        position_ms: snap.position_ms,
        observed_at: now_ms(),
        next,
        ends: snap.track_ends,
    })
}

fn record(data: &mut Data, snap: &Snapshot, view: Status) {
    // Respect an external Stop as well as an explicit room Stop. An idle
    // room is allowed to start its first winner or continue after natural end.
    if view.state == Transport::Stopped {
        if let Some(last) = &data.status
            && last.state != Transport::Stopped
            && last.ends == view.ends
        {
            data.held = true;
        }
    } else if view.state == Transport::Playing {
        data.held = false;
    }
    if let Some((at, song)) = &data.committed
        && (view.state == Transport::Stopped
            || snap.index + 1 != *at
            || snap.queue.get(*at) != Some(&song.id))
    {
        data.committed = None;
    }
    data.status = Some(view);
    data.error.clone_from(&snap.error);
}

async fn observe(s: &AppState, r: &Room, snap: &Snapshot) -> ApiResult<()> {
    let cached = r.data().status.clone();
    let view = status(s, snap, cached).await?;
    record(&mut r.data(), snap, view);
    Ok(())
}

fn ready(data: &Data) -> bool {
    if data.held || data.committed.is_some() {
        return false;
    }
    let Some(age) = data.board.oldest() else {
        return false;
    };
    let Some(view) = &data.status else {
        return false;
    };
    match view.state {
        Transport::Stopped => age >= Duration::from_secs(4),
        Transport::Paused => false,
        Transport::Playing => view.current.as_ref().is_some_and(|song| {
            let duration = u64::try_from(song.duration_ms).unwrap_or_default();
            duration > 0
                && duration.saturating_sub(view.position_ms) <= 20_000.min((duration / 3).max(1000))
        }),
    }
}

async fn winner(s: &AppState, r: &Room, snap: &Snapshot) -> ApiResult<Option<Snapshot>> {
    if r.data().committed.is_some() {
        return Ok(None);
    }
    let Some(entry) = r.data().board.reserve() else {
        return Ok(None);
    };
    if snap.repeat == Repeat::One {
        r.data().board.finish(entry.id, false);
        return Err(ApiError::Conflict(
            "Turn off Repeat one to play requests.".into(),
        ));
    }
    let id = entry.song.id;
    // A rescan may have reassigned a numeric track id while guests voted.
    match requests::song(s, id).await {
        Ok(track) if entry.song.matches(&track) => {}
        Err(e @ ApiError::Internal(_)) => {
            r.data().board.finish(entry.id, false);
            return Err(e);
        }
        _ => {
            r.data().board.finish(entry.id, true);
            return Err(ApiError::NotFound("requested track"));
        }
    }
    let start = snap.state == Transport::Stopped;
    let result = if !start && snap.queue.get(snap.index + 1) == Some(&id) {
        Ok(snap.clone())
    } else {
        let c = if start {
            Command::Load {
                ids: vec![id],
                index: 0,
            }
        } else {
            Command::Insert {
                ids: vec![id],
                next: true,
            }
        };
        r.leader.control(s, r.user, snap, c, r.pause_history).await
    };
    let mut data = r.data();
    data.board.finish(entry.id, result.is_ok());
    let after = result?;
    if !start && after.queue.get(after.index + 1) == Some(&id) {
        data.committed = Some((after.index + 1, entry.song));
    }
    Ok(Some(after))
}

pub(super) async fn host(s: &AppState, r: &Room, action: ListeningAction) -> ApiResult<()> {
    let mut snap = r.leader.read(s, r.user).await?;
    let action = match action {
        ListeningAction::SceneTransport {
            session_id,
            revision,
            play,
        } => {
            if session_id != snap.session_id || revision != snap.revision {
                return Err(changed());
            }
            if play {
                ListeningAction::Play
            } else {
                ListeningAction::Pause
            }
        }
        other => other,
    };
    observe(s, r, &snap).await?;
    let command = match action {
        ListeningAction::Pause => {
            r.data().held = true;
            Command::Pause
        }
        ListeningAction::Stop => {
            r.data().held = true;
            Command::Stop
        }
        ListeningAction::Seek { position_ms } => Command::Seek {
            position_ms: position_ms.into(),
        },
        ListeningAction::Next | ListeningAction::Play => {
            let stopped = snap.state == Transport::Stopped;
            if (stopped || matches!(action, ListeningAction::Next))
                && let Some(after) = winner(s, r, &snap).await?
            {
                if stopped {
                    return observe(s, r, &after).await;
                }
                snap = after;
            }
            if matches!(action, ListeningAction::Next) {
                Command::Next
            } else {
                Command::Play
            }
        }
        _ => return Err(ApiError::BadRequest("Unknown player action.".into())),
    };
    let seek = matches!(command, Command::Seek { .. });
    let after = r
        .leader
        .control(s, r.user, &snap, command, r.pause_history)
        .await?;
    observe(s, r, &after).await?;
    if seek {
        sync::realign(r);
    }
    Ok(())
}

async fn tick(s: &AppState, r: &Room) -> ApiResult<()> {
    let snap = r.leader.read(s, r.user).await?;
    observe(s, r, &snap).await?;
    if ready(&r.data())
        && let Some(after) = winner(s, r, &snap).await?
    {
        observe(s, r, &after).await?;
    }
    Ok(())
}

pub(super) async fn run(s: AppState, room: Arc<Room>) {
    loop {
        let failed = {
            let _guard = room.controls.lock().await;
            if room.data().closed {
                return;
            }
            if room.authorized(&s).await.is_err() {
                sync::close(&s, &room).await;
                return;
            }
            let result = tick(&s, &room).await;
            if let Err(e) = &result {
                room.data().error = Some(e.to_string());
            }
            sync::update(&s, &room);
            result.is_err()
        };
        tokio::time::sleep(if failed {
            Duration::from_secs(3)
        } else {
            Duration::from_millis(650)
        })
        .await;
    }
}

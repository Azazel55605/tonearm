//! Independent followers. A slow or unreachable receiver must never stall
//! the leader, another output, votes or automatic selection.
use super::{
    ApiError, ApiResult, AppState, Command, Endpoint, Room, Snapshot, Target, Transport, Value,
    json, now_ms, playback::Status,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;
use tonearm_cast::{
    Repeat,
    connect::{Action, Queue},
};

pub(super) struct Follower {
    pub output: Endpoint,
    gate: Arc<AsyncMutex<()>>,
    inner: Mutex<Monitor>,
}

struct Monitor {
    offset: i64,
    force: bool,
    detached: bool,
    drift: Option<i64>,
    last_correction: Option<Instant>,
    measured: Option<i64>,
    error: Option<String>,
    // Only the queue we loaded is ours to modify or stop.
    queue: Option<Vec<i64>>,
    initial_revision: u64,
    last_state: Transport,
}

impl Follower {
    fn lock(&self) -> MutexGuard<'_, Monitor> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn view(&self) -> Value {
        let m = self.lock();
        json!({"output":self.output,"offsetMs":m.offset,"driftMs":m.drift,
            "measuredAt":m.measured,"error":m.error,"state":m.last_state})
    }
    fn check(&self, snap: &Snapshot) -> ApiResult<()> {
        let m = self.lock();
        if m.detached
            || m.queue
                .as_ref()
                .map_or_else(|| snap.revision != m.initial_revision, |q| q != &snap.queue)
        {
            return Err(ApiError::Conflict(
                "Another controller changed this output. Detach and add it again.".into(),
            ));
        }
        Ok(())
    }
    async fn control(
        &self,
        s: &AppState,
        r: &Room,
        snap: &Snapshot,
        cmd: Command,
    ) -> ApiResult<Snapshot> {
        self.check(snap)?;
        // Receiver mirrors must not record a second history entry.
        if matches!(self.output.target, Target::Connect { .. }) {
            let control = tonearm_cast::Control {
                session_id: Some(snap.session_id.clone()),
                revision: Some(snap.revision),
                command: cmd,
                pause_history: true,
            };
            return self
                .output
                .native(s, r.user, snap, Action::Transport { control })
                .await;
        }
        self.output.control(s, r.user, snap, cmd, true).await
    }
    async fn stop(&self, s: &AppState, r: &Room) -> ApiResult<()> {
        if self.lock().queue.is_none() {
            return Ok(());
        }
        let snap = self.output.read(s, r.user).await?;
        if self.lock().queue.as_ref() == Some(&snap.queue) && snap.state != Transport::Stopped {
            self.output
                .control(s, r.user, &snap, Command::Stop, true)
                .await?;
        }
        Ok(())
    }
    async fn release(&self, s: &AppState, r: &Room) -> ApiResult<()> {
        self.lock().detached = true;
        let _guard = self.gate.lock().await;
        self.stop(s, r).await
    }
}

fn offset(value: i64) -> ApiResult<i64> {
    if value.abs_diff(0) > 5000 {
        return Err(ApiError::Unprocessable(
            "Choose an offset between -5000 and 5000 ms.".into(),
        ));
    }
    Ok(value)
}
pub(super) async fn attach(
    s: &AppState,
    r: &Room,
    target: Target,
    offset_ms: i64,
) -> ApiResult<()> {
    let offset = offset(offset_ms)?;
    let (output, snapshot) = Endpoint::resolve(s, r.user, target).await?;
    let follower = Follower {
        output,
        gate: Arc::default(),
        inner: Mutex::new(Monitor {
            offset,
            force: true,
            detached: false,
            drift: None,
            last_correction: None,
            measured: None,
            error: None,
            queue: None,
            initial_revision: snapshot.revision,
            last_state: snapshot.state,
        }),
    };
    s.rooms.attach(r, Arc::new(follower))
}
pub(super) fn configure(room: &Room, target: &Target, value: Option<i64>) -> ApiResult<()> {
    let data = room.data();
    let f = data
        .followers
        .iter()
        .find(|f| f.output.target == *target)
        .ok_or(ApiError::NotFound("room output"))?;
    let mut m = f.lock();
    if let Some(value) = value {
        m.offset = offset(value)?;
    }
    m.force = true;
    Ok(())
}
pub(super) async fn detach(s: &AppState, r: &Room, target: &Target) -> ApiResult<()> {
    let f = r
        .data()
        .followers
        .iter()
        .find(|f| f.output.target == *target)
        .cloned()
        .ok_or(ApiError::NotFound("room output"))?;
    let result = f.release(s, r).await;
    r.data().followers.retain(|v| !Arc::ptr_eq(v, &f));
    result
}
pub(super) async fn close(s: &AppState, r: &Room) {
    let outputs = {
        let mut d = r.data();
        d.closed = true;
        d.followers.clone()
    };
    futures_util::future::join_all(outputs.iter().map(|f| f.release(s, r))).await;
    s.rooms.lock().remove(&r.id);
}

pub(super) fn update(s: &AppState, room: &Arc<Room>) {
    let outputs = room.data().followers.clone();
    for f in outputs {
        let Ok(guard) = f.gate.clone().try_lock_owned() else {
            continue;
        };
        let s = s.clone();
        let r = room.clone();
        tokio::spawn(async move {
            let _guard = guard;
            let result = follow(&s, &r, &f).await;
            let mut monitor = f.lock();
            monitor.measured = Some(now_ms());
            monitor.error = result.err().map(|e| e.to_string());
        });
    }
}

pub(super) fn realign(room: &Room) {
    for f in &room.data().followers {
        f.lock().force = true;
    }
}

// Positive offsets delay sound at an output that is ahead of the others.
fn position(view: &Status, at: i64, offset: i64) -> u64 {
    let elapsed = if view.state == Transport::Playing {
        at.saturating_sub(view.observed_at).max(0)
    } else {
        0
    };
    let end = view
        .current
        .as_ref()
        .and_then(|t| u64::try_from(t.duration_ms).ok())
        .filter(|v| *v > 0)
        .unwrap_or(u64::MAX);
    view.position_ms
        .saturating_add_signed(elapsed.saturating_sub(offset))
        .min(end - 1)
}

async fn load(
    s: &AppState,
    r: &Room,
    f: &Follower,
    view: &Status,
    snap: &Snapshot,
    id: i64,
) -> ApiResult<Snapshot> {
    f.check(snap)?;
    let loaded = match &f.output.target {
        Target::Connect { .. } => {
            // Restore paused first. Network and decoder setup happen before
            // the timed cue. Resolve on the target using its own credentials.
            let offset = f.lock().offset;
            let queue = Queue {
                continuation: None,
                ids: std::iter::once(id).chain(view.next).collect(),
                index: 0,
                shuffle: false,
                repeat: Repeat::Off,
                position_ms: position(view, now_ms(), offset),
            };
            f.output
                .native(
                    s,
                    r.user,
                    snap,
                    Action::Transfer {
                        queue,
                        play: false,
                        output: None,
                    },
                )
                .await?
        }
        Target::Cast { .. } => {
            // Only the leader chooses the transition. Load one item, then
            // let preload() attach the next URI after alignment. A multi-
            // track URL here could advance this speaker up to 15 s early.
            f.control(
                s,
                r,
                snap,
                Command::Load {
                    ids: vec![id],
                    index: 0,
                },
            )
            .await?
        }
    };
    f.lock().queue = Some(loaded.queue.clone());
    Ok(loaded)
}

async fn align(
    s: &AppState,
    r: &Room,
    f: &Follower,
    view: &Status,
    mut snap: Snapshot,
    offset: i64,
) -> ApiResult<Snapshot> {
    f.check(&snap)?;
    if view.state == Transport::Playing && f.output.timed {
        let at_ms = now_ms() + 600;
        let action = Action::Align {
            at_ms,
            position_ms: position(view, at_ms, offset),
        };
        return f.output.native(s, r.user, &snap, action).await;
    }
    if view.state == Transport::Paused && snap.state == Transport::Playing {
        snap = f.control(s, r, &snap, Command::Pause).await?;
    }
    let position_ms = position(view, now_ms(), offset);
    if snap.position_ms.abs_diff(position_ms) > 100 {
        snap = f
            .control(s, r, &snap, Command::Seek { position_ms })
            .await?;
    }
    if view.state == Transport::Playing && snap.state != Transport::Playing {
        snap = f.control(s, r, &snap, Command::Play).await?;
    }
    Ok(snap)
}

async fn follow(s: &AppState, r: &Room, f: &Follower) -> ApiResult<()> {
    let mut view = r.data().status.clone().ok_or_else(super::missing)?;
    if now_ms().saturating_sub(view.observed_at) > 4500 {
        f.stop(s, r).await?;
        return Err(ApiError::Conflict("Waiting for the leader.".into()));
    }
    if view.state == Transport::Stopped {
        f.stop(s, r).await?;
        let mut m = f.lock();
        m.last_state = Transport::Stopped;
        m.drift = None;
        return Ok(());
    }
    let id = view.current.as_ref().ok_or_else(super::missing)?.id;
    let mut snap = f.output.read(s, r.user).await?;
    f.check(&snap)?;
    let (first, offset, force, cooled, last) = {
        let mut m = f.lock();
        let cooldown = if f.output.timed { 4 } else { 10 };
        (
            m.queue.is_none(),
            m.offset,
            std::mem::take(&mut m.force),
            m.last_correction
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(cooldown)),
            m.last_state,
        )
    };
    let current = snap.queue.get(snap.index).copied();
    // Reports from two players can straddle the same gapless transition.
    // Never rewind the faster output for its first second of the next song.
    if !first
        && !force
        && current != Some(id)
        && current.is_some()
        && current == view.next
        && snap.position_ms < 1500
        && view.state == Transport::Playing
        && view.current.as_ref().is_some_and(|song| {
            song.duration_ms
                .saturating_sub(i64::try_from(view.position_ms).unwrap_or(i64::MAX))
                < 2000
        })
    {
        return Ok(());
    }
    let reload = first || current != Some(id);
    if reload || (snap.state == Transport::Stopped && (force || last == Transport::Stopped)) {
        snap = load(s, r, f, &view, &snap, id).await?;
        // A slow load may span a pause, seek or track change. Use the
        // newest position and never cue a song that the leader already left.
        view = r.data().status.clone().ok_or_else(super::missing)?;
        if view.current.as_ref().map(|t| t.id) != Some(id)
            || now_ms().saturating_sub(view.observed_at) > 4500
        {
            f.stop(s, r).await?;
            f.lock().force = true;
            return Ok(());
        }
    } else if snap.state == Transport::Stopped
        || (!force
            && last == Transport::Playing
            && snap.state == Transport::Paused
            && view.state == Transport::Playing)
    {
        // Do not repeatedly override a local stop or audio focus loss.
        return Err(ApiError::Conflict(
            "Playback was interrupted on this output. Resync to continue.".into(),
        ));
    }
    let expected = position(&view, now_ms(), offset);
    let drift = i64::try_from(snap.position_ms)
        .unwrap_or(i64::MAX)
        .saturating_sub(i64::try_from(expected).unwrap_or(i64::MAX));
    let tolerance = if f.output.timed && r.leader.timed {
        200
    } else {
        1500
    };
    f.lock().drift = Some(drift);
    let key = match f.output.target {
        Target::Cast { device } => Some(format!("rx-{device}")),
        Target::Connect { .. }
            if snap.session_id.len() == 16
                && snap.session_id.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Some(snap.session_id.clone())
        }
        Target::Connect { .. } => None,
    };
    if let Some(id) = key {
        s.casting
            .diagnostics
            .trace(id)
            .record(tonearm_core::diagnostics::Metric::DriftMs, drift);
    }
    if reload || force || snap.state != view.state || (cooled && drift.abs_diff(0) > tolerance) {
        snap = align(s, r, f, &view, snap, offset).await?;
        f.lock().last_correction = Some(Instant::now());
    }
    f.lock().last_state = snap.state;
    preload(s, r, f, snap, view.next).await
}

// Keep exactly one upcoming track. Replacing it when voting closes also
// invalidates the receiver or engine's previously prepared next track.
async fn preload(
    s: &AppState,
    r: &Room,
    f: &Follower,
    mut snap: Snapshot,
    next: Option<i64>,
) -> ApiResult<()> {
    let upcoming = snap.queue.get(snap.index + 1).copied();
    if upcoming == next {
        return Ok(());
    }
    if upcoming.is_some() {
        snap = f.control(s, r, &snap, Command::ClearUpcoming).await?;
        f.lock().queue = Some(snap.queue.clone());
    }
    if let Some(id) = next {
        let after = f
            .control(
                s,
                r,
                &snap,
                Command::Insert {
                    ids: vec![id],
                    next: true,
                },
            )
            .await?;
        f.lock().queue = Some(after.queue);
    }
    Ok(())
}

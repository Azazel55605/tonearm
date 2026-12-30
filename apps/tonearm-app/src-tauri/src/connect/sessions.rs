//! Private per-account checkpoints. Undo lives only for the lifetime of the
//! engine. Only successful mutations move the history cursor.
use super::{Live, PlayerEvent, Queue, State, local};
use crate::{AppState, blocking, save_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError, atomic::Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use tonearm_cast::connect::{MAX_QUEUE, incarnation};
use tonearm_engine::{Command, QueueEdit};

const LAST: &str = "last";
const CHANGED: &str = "Playback changed. Refresh the queue and try again.";

#[derive(Clone, Serialize, Deserialize)]
struct Checkpoint {
    queue: Queue,
    state: State,
}

impl Checkpoint {
    fn capture(live: &Live) -> Option<Self> {
        let s = &live.snapshot;
        if live.mirror.active
            || live.mirror.pending.is_some()
            || s.queue.len() > MAX_QUEUE
            || s.queue.contains(&0)
            || (!s.queue.is_empty() && s.index >= s.queue.len())
        {
            return None;
        }
        let mut queue = Queue::from_snapshot(s);
        queue.position_ms = live.audible_position();
        Some(Self {
            queue,
            state: s.state,
        })
    }
}

#[derive(Default)]
struct History {
    revision: u64,
    loaded: bool,
    undo: Vec<Checkpoint>,
    redo: Vec<Checkpoint>,
}
fn push(stack: &mut Vec<Checkpoint>, entry: Checkpoint) {
    stack.push(entry);
    let mut tracks: usize = stack.iter().map(|e| e.queue.ids.len()).sum();
    while stack.len() > 30 || tracks > 100_000 {
        tracks -= stack.remove(0).queue.ids.len();
    }
}
impl History {
    fn edited(&mut self, old: Option<Checkpoint>, kind: QueueEdit, revision: u64) {
        self.revision = revision;
        if kind == QueueEdit::Refill {
            return;
        }
        if let Some(old) = old {
            match kind {
                QueueEdit::Local => {
                    self.redo.clear();
                    if !old.queue.ids.is_empty() {
                        push(&mut self.undo, old);
                    }
                    return;
                }
                QueueEdit::Undo => {
                    self.undo.pop();
                    push(&mut self.redo, old);
                    return;
                }
                QueueEdit::Redo => {
                    self.redo.pop();
                    push(&mut self.undo, old);
                    return;
                }
                _ => {}
            }
        }
        self.undo.clear();
        self.redo.clear();
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    account: Option<String>,
    id: String,
    name: String,
    updated_at: u64,
    saved: Checkpoint,
}
impl Entry {
    fn summary(&self) -> Value {
        let q = &self.saved.queue;
        json!({"id":self.id,"name":self.name,"updatedAt":self.updated_at,"trackCount":q.ids.len(),
            "trackId":q.ids.get(q.index),"index":q.index,"positionMs":q.position_ms,"shuffle":q.shuffle,
            "repeat":q.repeat,"state":self.saved.state,"radio":q.continuation.is_some()})
    }
}

pub(super) struct Sessions {
    path: PathBuf,
    named: Mutex<Vec<Entry>>,
    automatic: Mutex<Vec<Entry>>,
    history: Mutex<History>,
    dirty: Notify,
}

impl Sessions {
    pub(super) fn new(dir: &Path) -> Self {
        let load = |file: &str| {
            Mutex::new(
                std::fs::read(dir.join(file))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default(),
            )
        };
        Self {
            path: dir.to_owned(),
            named: load("sessions.json"),
            automatic: load("session-last.json"),
            history: Mutex::default(),
            dirty: Notify::new(),
        }
    }

    pub(super) fn reset(&self) {
        let mut h = self.history.lock().unwrap_or_else(PoisonError::into_inner);
        h.loaded = false;
        h.undo.clear();
        h.redo.clear();
    }

    pub(super) fn observe(&self, l: &Live, e: &PlayerEvent) {
        if let PlayerEvent::Queue { ids, .. } = e
            && !ids.is_empty()
            && !l.mirror.active
            && l.mirror.pending.is_none()
        {
            self.history
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .loaded = true;
        }
        if let PlayerEvent::Edited { kind, revision } = e {
            let old = if *kind == QueueEdit::Refill {
                None
            } else {
                Checkpoint::capture(l)
            };
            self.history
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .edited(old, *kind, *revision);
        }
        if matches!(
            e,
            PlayerEvent::Queue { .. }
                | PlayerEvent::Track { .. }
                | PlayerEvent::State { .. }
                | PlayerEvent::Modes { .. }
                | PlayerEvent::Position { .. }
                | PlayerEvent::Continuation(_)
                | PlayerEvent::QueueEnded
        ) {
            self.dirty.notify_one();
        }
    }

    fn entries(&self, id: &str) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        let disk = if id == LAST {
            &self.automatic
        } else {
            &self.named
        };
        disk.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn write(
        &self,
        account: Option<String>,
        id: &str,
        entry: Option<(String, Checkpoint)>,
    ) -> Result<(), String> {
        let mut disk = self.entries(id);
        let mut next = disk.clone();
        next.retain(|e| e.account != account || e.id != id);
        if let Some((name, saved)) = entry {
            if id != LAST
                && next
                    .iter()
                    .filter(|e| e.account == account && e.id != LAST)
                    .count()
                    >= 50
            {
                return Err("Delete a saved queue before saving another.".into());
            }
            next.push(Entry {
                account,
                id: id.to_owned(),
                name,
                saved,
                updated_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
                    .try_into()
                    .unwrap_or_default(),
            });
        } else if next.len() == disk.len() {
            return Ok(());
        }
        let file = if id == LAST {
            "session-last.json"
        } else {
            "sessions.json"
        };
        save_json(&self.path.join(file), &next)?;
        *disk = next;
        Ok(())
    }

    fn read(&self, account: Option<&str>, id: &str) -> Option<Checkpoint> {
        self.entries(id)
            .iter()
            .find(|e| e.account.as_deref() == account && e.id == id)
            .map(|e| e.saved.clone())
    }
}

pub(crate) fn flush(s: &AppState) {
    let sessions = &s.connect.sessions;
    let (account, saved) = {
        let live = s.connect.lock();
        if live.snapshot.error.is_some()
            || !sessions
                .history
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .loaded
        {
            return;
        }
        let Some(checkpoint) = Checkpoint::capture(&live) else {
            return;
        };
        (
            live.account.clone(),
            (!checkpoint.queue.ids.is_empty()).then_some(("Last session".into(), checkpoint)),
        )
    };
    if let Err(e) = sessions.write(account, LAST, saved) {
        eprintln!("Could not save playback session: {e}");
    }
}

pub(crate) async fn persist(s: AppState) {
    loop {
        s.connect.sessions.dirty.notified().await;
        tokio::time::sleep(Duration::from_millis(450)).await;
        let copy = s.clone();
        let _ = tokio::task::spawn_blocking(move || flush(&copy)).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Guard {
    session_id: String,
    revision: u64,
}
impl Guard {
    fn check(&self, l: &Live) -> Result<(), String> {
        if self.session_id != l.snapshot.session_id
            || self.revision != l.snapshot.revision
            || l.mirror.active
            || l.mirror.pending.is_some()
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

#[tauri::command]
pub(crate) async fn sessions_get(app: AppHandle) -> Result<Value, String> {
    blocking(app, |s| {
        let sessions = &s.connect.sessions;
        let active = !s.cast_system.active() && !s.sendspin.enabled();
        let last = sessions.entries(LAST);
        let named = sessions.entries("");
        let l = s.connect.lock();
        let h = sessions
            .history
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let summaries = last
            .iter()
            .chain(named.iter().rev())
            .filter(|e| e.account == l.account)
            .map(Entry::summary)
            .collect::<Vec<_>>();
        let current = &l.snapshot;
        let local = active && !l.mirror.active && l.mirror.pending.is_none();
        Ok(json!({
            "guard": {"sessionId": current.session_id, "revision": current.revision},
            "canUndo": local && !h.undo.is_empty(),
            "canRedo": local && !h.redo.is_empty(),
            "canSave": local && !current.queue.is_empty() && current.queue.len() <= MAX_QUEUE,
            "sessions": summaries
        }))
    })
    .await
}

#[tauri::command]
pub(crate) async fn sessions_save(
    app: AppHandle,
    guard: Guard,
    name: String,
) -> Result<String, String> {
    let id = blocking(app.clone(), move |s| {
        if s.cast_system.active() || s.sendspin.enabled() {
            return Err("Return to local playback first.".into());
        }
        let l = s.connect.lock();
        guard.check(&l)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
            return Err("Use a name between 1 and 80 characters.".into());
        }
        let saved = Checkpoint::capture(&l)
            .filter(|c| !c.queue.ids.is_empty())
            .ok_or("Choose a queue to save.")?;
        let account = l.account.clone();
        drop(l);
        let id = incarnation()?;
        s.connect
            .sessions
            .write(account, &id, Some((name.into(), saved)))?;
        Ok(id)
    })
    .await?;
    let _ = app.emit("sessions-changed", ());
    Ok(id)
}

#[tauri::command]
pub(crate) async fn sessions_delete(app: AppHandle, id: String) -> Result<(), String> {
    if id == LAST {
        return Err("The last session is managed automatically.".into());
    }
    blocking(app.clone(), move |s| {
        let account = s.connect.lock().account.clone();
        s.connect.sessions.write(account, &id, None)
    })
    .await?;
    let _ = app.emit("sessions-changed", ());
    Ok(())
}

fn rows(s: &AppState, ids: &[i64]) -> Result<Vec<Value>, String> {
    let mut found = HashMap::new();
    let positive: Vec<_> = ids.iter().copied().filter(|i| *i > 0).collect();
    for chunk in positive.chunks(160) {
        let list = chunk
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let tracks = s.server.get(&format!("cast/queue/tracks?ids={list}"))?;
        for t in tracks.as_array().ok_or("Invalid track list.")? {
            if let Some(id) = t["id"].as_i64() {
                found.insert(id, t.clone());
            }
        }
    }
    for &id in ids.iter().filter(|i| **i < 0) {
        if let std::collections::hash_map::Entry::Vacant(e) = found.entry(id) {
            e.insert(s.track_metadata(id)?);
        }
    }
    ids.iter()
        .map(|id| {
            found
                .get(id)
                .cloned()
                .ok_or_else(|| "A track is no longer available.".into())
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Edit {
    Undo,
    Redo,
}

#[tauri::command]
pub(crate) async fn sessions_edit(
    app: AppHandle,
    guard: Guard,
    action: Edit,
) -> Result<(), String> {
    let kind = match action {
        Edit::Undo => QueueEdit::Undo,
        Edit::Redo => QueueEdit::Redo,
    };
    restore(app, Some(guard), None, kind, None)
        .await
        .map(|_| ())
}

#[tauri::command]
pub(crate) async fn sessions_open(app: AppHandle, guard: Guard, id: String) -> Result<(), String> {
    restore(app, Some(guard), Some(id), QueueEdit::Local, None)
        .await
        .map(|_| ())
}

#[tauri::command]
pub(crate) async fn sessions_recover(app: AppHandle) -> Result<bool, String> {
    restore(app, None, Some(LAST.into()), QueueEdit::Recover, None).await
}

/// A scene may replace the queue only at the checked revision. Restoring it
/// is a guarded, paused undo, including when there was no previous queue.
pub(crate) async fn scene_queue(
    app: AppHandle,
    expected: &tonearm_cast::Snapshot,
    next: Queue,
    play: bool,
) -> Result<(), String> {
    let guard = Guard {
        session_id: expected.session_id.clone(),
        revision: expected.revision,
    };
    let kind = if play {
        QueueEdit::Local
    } else {
        QueueEdit::Undo
    };
    restore(app, Some(guard), None, kind, Some((next, play)))
        .await
        .map(|_| ())
}

fn validate_queue(queue: &Queue) -> Result<(), String> {
    if queue.ids.len() > MAX_QUEUE
        || queue.ids.contains(&0)
        || queue
            .continuation
            .as_ref()
            .is_some_and(|c| !c.station.valid())
    {
        return Err("Invalid saved queue.".into());
    }
    Ok(())
}

async fn restore(
    app: AppHandle,
    guard: Option<Guard>,
    id: Option<String>,
    kind: QueueEdit,
    scene: Option<(Queue, bool)>,
) -> Result<bool, String> {
    let s = app.state::<AppState>();
    let _serial = s.connect.serial.lock().await;
    let sessions = &s.connect.sessions;
    let (guard, account, expected, old, playing, failures) = {
        let l = s.connect.lock();
        let h = sessions
            .history
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if kind == QueueEdit::Recover
            && (!l.snapshot.queue.is_empty() || h.loaded || l.mirror.active)
        {
            return Ok(true);
        }
        let guard = guard.unwrap_or_else(|| Guard {
            session_id: l.snapshot.session_id.clone(),
            revision: l.snapshot.revision,
        });
        guard.check(&l)?;
        let old = match kind {
            QueueEdit::Undo => h.undo.last(),
            QueueEdit::Redo => h.redo.last(),
            _ => None,
        }
        .cloned();
        (
            guard,
            l.account.clone(),
            h.revision,
            old,
            l.snapshot.state == State::Playing,
            l.failures,
        )
    };
    let forced = scene.as_ref().map(|(_, play)| *play);
    let old = scene
        .map(|(queue, _)| Checkpoint {
            queue,
            state: State::Paused,
        })
        .or(old);
    let Some(saved) = old.or_else(|| sessions.read(account.as_deref(), id.as_deref()?)) else {
        return if kind == QueueEdit::Recover {
            Ok(false)
        } else {
            Err("That session is no longer available.".into())
        };
    };
    if s.cast_system.active() || s.sendspin.enabled() {
        return Err("Return to local playback first.".into());
    }
    let play = forced.unwrap_or(
        playing
            && matches!(kind, QueueEdit::Undo | QueueEdit::Redo)
            && saved.state == State::Playing,
    );
    let queue = saved.queue;
    validate_queue(&queue)?;
    let ids = queue.ids.clone();
    let tracks = blocking(app.clone(), move |s| rows(s, &ids)).await?;
    guard.check(&s.connect.lock())?;
    let items = local::prepare_rows(&s, Some(&app), &tracks, play)?;
    let cmd = local::restore(
        items,
        queue,
        play,
        false,
        Instant::now() + Duration::from_secs(12),
        kind,
        Some(expected),
    );
    let mut receiver = s.connect.applied.subscribe();
    let fence = s.connect.next_fence.fetch_add(1, Ordering::Relaxed);
    {
        let player = s.playback();
        guard.check(&s.connect.lock())?;
        if s.cast_system.active() || s.sendspin.enabled() {
            return Err(CHANGED.into());
        }
        player.send(cmd);
        player.send(Command::Fence(fence));
    }
    tokio::time::timeout(Duration::from_secs(13), receiver.wait_for(|v| *v == fence))
        .await
        .map_err(|_| "The audio output timed out.")?
        .map_err(|_| "Player stopped.")?;
    let l = s.connect.lock();
    if l.failures != failures {
        return Err(l.last_error.clone());
    }
    s.server
        .trace()
        .record(tonearm_core::diagnostics::Metric::Restored, 0);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_cast::{Repeat, Snapshot};
    fn saved(ids: Vec<i64>) -> Checkpoint {
        let s = Snapshot {
            queue: ids,
            position_ms: 1245,
            shuffle: true,
            repeat: Repeat::One,
            ..Snapshot::default()
        };
        Checkpoint {
            queue: Queue::from_snapshot(&s),
            state: State::Playing,
        }
    }
    #[test]
    fn undo_redo_replacement_and_external_invalidation() {
        let mut h = History::default();
        h.edited(Some(saved(vec![1, 2])), QueueEdit::Local, 1);
        h.edited(None, QueueEdit::Refill, 2);
        assert_eq!(h.undo.last().unwrap().queue.ids, [1, 2]);
        h.edited(Some(saved(vec![3])), QueueEdit::Undo, 3);
        assert_eq!(h.redo.last().unwrap().queue.ids, [3]);
        h.edited(Some(saved(vec![1, 2])), QueueEdit::Redo, 4);
        assert_eq!(h.undo.len(), 1);
        h.edited(Some(saved(vec![3])), QueueEdit::External, 5);
        assert!(h.undo.is_empty() && h.redo.is_empty());
    }
    #[test]
    fn saves_are_scoped_and_preserve_order_and_modes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Sessions::new(dir.path());
        let owner = Some("owner".into());
        for id in ["one", "two", LAST] {
            db.write(
                owner.clone(),
                id,
                Some((id.into(), saved(vec![42, -1, 42]))),
            )
            .unwrap();
        }
        let db = Sessions::new(dir.path());
        assert!(db.read(None, LAST).is_none());
        let c = db.read(owner.as_deref(), LAST).unwrap();
        assert_eq!(c.queue, saved(vec![42, -1, 42]).queue);
        assert_eq!(c.state, State::Playing);
        db.write(owner.clone(), "one", None).unwrap();
        assert!(db.read(owner.as_deref(), "one").is_none());
        assert!(db.read(owner.as_deref(), "two").is_some());
    }
}

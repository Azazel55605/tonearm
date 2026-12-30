//! The sleep timer: a number of minutes, or the end of the track or album. It runs here rather
//! than in the web view, which Android slows down while the screen is off.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{Emitter, Manager};
use tonearm_engine::{Command, StopPoint};

use crate::AppState;
use crate::playback::PlayerEvent;

/// The minute choices the menu offers.
pub const MINUTES: [u32; 4] = [15, 30, 45, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Off,
    Minutes,
    Track,
    Album,
}

/// What the web view shows: the mode, and for minutes when they run out (Unix ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SleepState {
    pub mode: Mode,
    pub ends_at: Option<u64>,
}

impl SleepState {
    pub const OFF: Self = Self {
        mode: Mode::Off,
        ends_at: None,
    };

    /// The engine's stop point for this timer.
    #[must_use]
    pub fn stop_point(self) -> Option<StopPoint> {
        match self.mode {
            Mode::Track => Some(StopPoint::Track),
            Mode::Album => Some(StopPoint::Album),
            Mode::Off | Mode::Minutes => None,
        }
    }
}

impl Default for SleepState {
    fn default() -> Self {
        Self::OFF
    }
}

/// Reads a `sleep_set` request; `now_ms` is Unix time in milliseconds.
pub fn parse(mode: &str, minutes: Option<u32>, now_ms: u64) -> Result<SleepState, String> {
    let state = |mode| SleepState {
        mode,
        ends_at: None,
    };
    match mode {
        "off" => Ok(SleepState::OFF),
        "track" => Ok(state(Mode::Track)),
        "album" => Ok(state(Mode::Album)),
        "minutes" => match minutes {
            Some(m) if MINUTES.contains(&m) => Ok(SleepState {
                mode: Mode::Minutes,
                ends_at: Some(now_ms.saturating_add(u64::from(m) * 60_000)),
            }),
            other => Err(format!(
                "A sleep timer runs for 15, 30, 45 or 60 minutes, not {other:?}."
            )),
        },
        other => Err(format!("unknown sleep timer mode {other:?}")),
    }
}

/// Whether a receiver moving between tracks of albums `from` and `to` ends this timer.
#[must_use]
pub fn receiver_stops(mode: Mode, from: Option<i64>, to: Option<i64>) -> bool {
    match mode {
        Mode::Track => true,
        Mode::Album => from.is_none() || from != to,
        Mode::Off | Mode::Minutes => false,
    }
}

#[derive(Default)]
struct Inner {
    state: SleepState,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    /// A task already waking up must not consume a replacement timer.
    generation: u64,
}

/// The current timer.
#[derive(Default)]
pub struct Sleep(Mutex<Inner>);

impl Sleep {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self) -> SleepState {
        self.lock().state
    }

    /// Replaces the timer. With `wait`, `fire` runs once that time has passed, unless the timer
    /// was replaced or ended first.
    pub fn set(
        self: &Arc<Self>,
        state: SleepState,
        wait: Option<Duration>,
        fire: impl FnOnce() + Send + 'static,
    ) {
        let mut inner = self.lock();
        if let Some(task) = inner.task.take() {
            task.abort();
        }
        inner.state = state;
        inner.generation = inner.generation.wrapping_add(1);
        let generation = inner.generation;
        let Some(wait) = wait else { return };
        let me = Arc::downgrade(self);
        let deadline = SystemTime::now() + wait;
        inner.task = Some(tauri::async_runtime::spawn(async move {
            // While paused the phone can suspend. Tokio's monotonic clock then
            // stops, so recheck the wall deadline after waking up.
            while let Ok(remaining) = deadline.duration_since(SystemTime::now()) {
                tokio::time::sleep(remaining.min(Duration::from_secs(1))).await;
            }
            if let Some(me) = me.upgrade() {
                let mut inner = me.lock();
                if inner.generation == generation && inner.state.mode == Mode::Minutes {
                    inner.state = SleepState::OFF;
                    inner.task.take();
                    drop(inner);
                    fire();
                }
            }
        }));
    }

    /// Check and consume in one operation so a boundary cannot cancel a minute timer.
    fn clear_if(&self, applies: impl FnOnce(Mode) -> bool) -> bool {
        let mut inner = self.lock();
        if inner.state.mode == Mode::Off || !applies(inner.state.mode) {
            return false;
        }
        inner.state = SleepState::OFF;
        if let Some(task) = inner.task.take() {
            task.abort();
        }
        true
    }
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn emit(app: &tauri::AppHandle, state: SleepState) {
    #[cfg(target_os = "android")]
    crate::android::sleep_timer(state.mode != Mode::Off);
    let _ = app.emit("sleep", state);
}

/// Ends the timer and the engine's stop point, and tells the web view.
fn end_timer(app: &tauri::AppHandle, s: &AppState, applies: impl FnOnce(Mode) -> bool) -> bool {
    if !s.sleep.clear_if(applies) {
        return false;
    }
    s.playback().send(Command::StopAfter(None));
    emit(app, SleepState::OFF);
    true
}

#[tauri::command]
pub(super) fn sleep_get(s: tauri::State<'_, AppState>) -> SleepState {
    s.sleep.get()
}

#[tauri::command]
pub(super) fn sleep_set(
    app: tauri::AppHandle,
    mode: String,
    minutes: Option<u32>,
) -> Result<SleepState, String> {
    let state = parse(&mode, minutes, now_ms())?;
    install(&app, state);
    Ok(state)
}

pub(super) fn install(app: &tauri::AppHandle, state: SleepState) {
    let s = app.state::<AppState>();
    let wait = state
        .ends_at
        .map(|end| Duration::from_millis(end.saturating_sub(now_ms())));
    let handle = app.clone();
    s.sleep.set(state, wait, move || expire(&handle));
    sync_stop_point(&s);
    emit(app, state);
}

/// The minutes are up: pause the receiver the app controls, or fade out here.
fn expire(app: &tauri::AppHandle) {
    emit(app, SleepState::OFF);
    let Some(s) = app.try_state::<AppState>() else {
        return;
    };
    if !s.cast_system.pause_receiver(app.clone()) {
        s.playback().send(Command::SleepFade);
    }
}

/// A track timer follows the selected output. The inactive local queue must play freely.
pub fn sync_stop_point(s: &AppState) {
    let point = if s.cast_system.active() {
        None
    } else {
        s.sleep.get().stop_point()
    };
    s.playback().send(Command::StopAfter(point));
}

pub fn engine_event(app: &tauri::AppHandle, s: &AppState, event: &PlayerEvent) {
    // Minute timers are already consumed when the fade starts. A new choice made during
    // the fade must survive the earlier timer's Stopped event.
    match event {
        PlayerEvent::Stopped {
            reason: "stopPoint",
        } if !s.cast_system.active() => {
            end_timer(app, s, |mode| matches!(mode, Mode::Track | Mode::Album));
        }
        PlayerEvent::QueueEnded if !s.cast_system.active() => {
            end_timer(app, s, |_| true);
        }
        _ => {}
    }
}

pub fn receiver_ended(app: &tauri::AppHandle) {
    if let Some(s) = app.try_state::<AppState>() {
        end_timer(app, &s, |_| true);
    }
}

/// A receiver has started another track. When true, leave it paused at the start.
pub fn receiver_track(app: &tauri::AppHandle, from: Option<i64>, to: Option<i64>) -> bool {
    let Some(s) = app.try_state::<AppState>() else {
        return false;
    };
    end_timer(app, &s, |mode| receiver_stops(mode, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn parses_the_choices() {
        assert_eq!(parse("off", None, 0).unwrap(), SleepState::OFF);
        assert_eq!(
            parse("minutes", Some(30), 1_000).unwrap(),
            SleepState {
                mode: Mode::Minutes,
                ends_at: Some(1_801_000)
            }
        );
        assert_eq!(parse("track", None, 0).unwrap().mode, Mode::Track);
        assert_eq!(parse("album", None, 0).unwrap().mode, Mode::Album);
        assert!(parse("minutes", Some(20), 0).is_err());
        assert!(parse("minutes", None, 0).is_err());
        assert!(parse("later", None, 0).is_err());
    }

    #[test]
    fn serialises_for_the_web_view() {
        let json = serde_json::to_value(SleepState {
            mode: Mode::Minutes,
            ends_at: Some(5),
        })
        .unwrap();
        assert_eq!(json, serde_json::json!({"mode": "minutes", "endsAt": 5}));
    }

    #[test]
    fn receivers_stop_at_the_right_track() {
        assert!(receiver_stops(Mode::Track, Some(1), Some(1)));
        assert!(!receiver_stops(Mode::Album, Some(1), Some(1)));
        assert!(receiver_stops(Mode::Album, Some(1), Some(2)));
        assert!(receiver_stops(Mode::Album, None, Some(2)));
        assert!(!receiver_stops(Mode::Minutes, Some(1), Some(2)));
        assert!(!receiver_stops(Mode::Off, Some(1), Some(2)));
    }

    #[test]
    fn a_replaced_timer_never_fires() {
        let sleep = Arc::new(Sleep::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let first = tx.clone();
        sleep.set(
            parse("minutes", Some(15), 0).unwrap(),
            Some(Duration::from_millis(40)),
            move || {
                first.send(15).unwrap();
            },
        );
        sleep.set(
            parse("minutes", Some(30), 0).unwrap(),
            Some(Duration::from_millis(80)),
            move || {
                tx.send(30).unwrap();
            },
        );
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 30);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        assert_eq!(sleep.get(), SleepState::OFF);
    }

    #[test]
    fn clearing_reports_whether_a_timer_was_set() {
        let sleep = Arc::new(Sleep::default());
        assert!(!sleep.clear_if(|_| true));
        sleep.set(parse("track", None, 0).unwrap(), None, || {});
        assert!(sleep.clear_if(|_| true));
        assert_eq!(sleep.get(), SleepState::OFF);
    }

    #[test]
    fn cancelling_a_timer_or_ending_the_queue_prevents_expiry() {
        let sleep = Arc::new(Sleep::default());
        let (tx, rx) = std::sync::mpsc::channel();
        sleep.set(
            parse("minutes", Some(15), 0).unwrap(),
            Some(Duration::from_millis(100)),
            move || {
                let _ = tx.send(());
            },
        );
        assert!(!sleep.clear_if(|mode| receiver_stops(mode, Some(1), Some(2))));
        assert!(sleep.clear_if(|_| true));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        );
        assert_eq!(sleep.get(), SleepState::OFF);
    }
}

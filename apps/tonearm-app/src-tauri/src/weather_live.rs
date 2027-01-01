//! The soundscape that follows the weather for as long as it plays. This runs
//! here rather than in the web view, which Android stops while the screen is
//! off. The place stays in memory: tracks, events and errors never have it.
use crate::{AppState, playback::PlayerEvent};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager};
use tonearm_core::ambient::weather::{self as scape, Listening, Outlook, Part, Sky};
use tonearm_core::ambient::{Mix, Preset};

/// How often to ask for the weather while it plays. The service measures every 15 minutes.
const REFRESH: u64 = 20 * 60;
/// After a failed request.
const RETRY: u64 = 5 * 60;
/// How often to plan the coming hours again from what's known.
const REPLAN: u64 = 30 * 60;
const TITLE: &str = "Weather outside";

#[allow(clippy::struct_excessive_bools)] // Independent facts, not one state.
struct Session {
    id: i64,
    take: u32,
    device: bool,
    place: (f64, f64),
    listening: Listening,
    outlook: Outlook,
    /// Unix seconds.
    asked: u64,
    planned: u64,
    failed: bool,
    /// What the engine was last told to play.
    mix: Mix,
    /// Its track is the one loaded on this device.
    loaded: bool,
    playing: bool,
    position_ms: u64,
    /// The track started, was resumed or moved. Play the weather of now, without a fade.
    jump: bool,
    /// The listener changed something.
    changed: bool,
}

#[derive(Default)]
struct Inner {
    session: Option<Session>,
    generation: u64,
    /// Of the track on this device, kept for leaving the last plan.
    position_ms: u64,
}

#[derive(Default)]
struct Shared {
    inner: Mutex<Inner>,
    wake: Condvar,
}

#[derive(Default, Clone)]
pub struct Live(Arc<Shared>);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

impl Session {
    fn scene(&self, time: u64) -> Mix {
        let (lat, lon) = self.place;
        scape::scape(
            self.outlook.sky(time),
            scape::part(time, lat, lon),
            self.listening,
        )
        .with_take(self.take)
    }

    fn plan(&mut self, time: u64) -> Mix {
        let playing = (!self.jump).then_some(&self.mix);
        let position = self.position_ms / 1000;
        self.mix = scape::journey(playing, position, |ahead| self.scene(time + ahead));
        self.planned = time;
        self.jump = false;
        self.changed = false;
        self.mix.clone()
    }

    fn wants_weather(&self, time: u64) -> bool {
        let wait = if self.failed { RETRY } else { REFRESH };
        self.loaded && self.playing && time >= self.asked + wait
    }

    fn wants_plan(&self, time: u64) -> bool {
        self.loaded && self.playing && (self.jump || self.changed || time >= self.planned + REPLAN)
    }

    fn status(&self, time: u64) -> Status {
        let (lat, lon) = self.place;
        Status {
            id: self.id,
            listening: self.listening,
            device: self.device,
            part: scape::part(time, lat, lon),
            sky: self.outlook.sky(time),
            checked_at: self.outlook.at * 1000,
            failed: self.failed,
            hours: self
                .outlook
                .hours
                .iter()
                .filter(|(end, _)| *end > time)
                // An hour is known by when it starts.
                .map(|(end, sky)| Hour {
                    at: (end - 3600) * 1000,
                    sky: *sky,
                })
                .take(12)
                .collect(),
        }
    }
}

#[derive(Clone, Serialize)]
struct Hour {
    at: u64,
    sky: Sky,
}

/// For the screen. Times are Unix milliseconds. Never add the place here.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    id: i64,
    listening: Listening,
    device: bool,
    part: Part,
    sky: Sky,
    checked_at: u64,
    failed: bool,
    hours: Vec<Hour>,
}

impl Live {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn install(&self, session: Session) -> u64 {
        let mut inner = self.lock();
        inner.generation += 1;
        inner.session = Some(session);
        self.0.wake.notify_all();
        inner.generation
    }

    /// Ends it and forgets the place. The sound that plays goes on as it is.
    pub fn stop(&self) {
        let mut inner = self.lock();
        inner.generation += 1;
        inner.session = None;
        self.0.wake.notify_all();
    }

    pub fn uses_device(&self) -> bool {
        self.lock().session.as_ref().is_some_and(|s| s.device)
    }

    /// Called from the player's event thread, so it only takes notes.
    pub fn event(&self, event: &PlayerEvent) {
        let mut inner = self.lock();
        if let PlayerEvent::Position { ms } = event {
            inner.position_ms = *ms;
        }
        let Some(s) = inner.session.as_mut() else {
            return;
        };
        match event {
            PlayerEvent::Track { id, .. } => {
                s.loaded = id.parse() == Ok(s.id);
                s.position_ms = 0;
                s.jump = true;
            }
            PlayerEvent::State { state } => {
                let playing = *state == "playing";
                // The day went on while it was paused.
                s.jump |= playing && !s.playing;
                s.playing = playing;
            }
            PlayerEvent::Position { ms } => {
                if s.loaded && ms.abs_diff(s.position_ms) > 5_000 {
                    s.jump = true;
                }
                s.position_ms = *ms;
            }
            _ => return,
        }
        if s.loaded && s.playing && s.jump {
            self.0.wake.notify_all();
        }
    }
}

fn run(app: &tauri::AppHandle, live: &Live, generation: u64) {
    let Some(state) = app.try_state::<AppState>().map(|s| s.inner().clone()) else {
        return;
    };
    let mut last: Option<(i64, Mix)> = None;
    let mut inner = live.lock();
    loop {
        let time = now();
        if inner.generation != generation {
            break;
        }
        let Some(s) = inner.session.as_mut() else {
            break;
        };
        let online = !state.server.info().is_some_and(|x| x.offline_mode);
        if online && s.wants_weather(time) {
            s.asked = time;
            let place = s.place;
            drop(inner);
            let fresh = tonearm_client::weather::outlook(place.0, place.1);
            inner = live.lock();
            if inner.generation != generation {
                break;
            }
            if let Some(s) = inner.session.as_mut() {
                s.failed = fresh.is_none();
                if let Some(outlook) = fresh {
                    s.outlook = outlook;
                    s.changed = true;
                }
                let _ = app.emit("weather-live", Some(s.status(now())));
            }
            continue;
        }
        if s.wants_plan(time) {
            let (id, mix, status) = (s.id, s.plan(time), s.status(time));
            last = Some((id, mix.clone()));
            drop(inner);
            send(&state, id, mix);
            let _ = app.emit("weather-live", Some(status));
            inner = live.lock();
            continue;
        }
        // The phone can sleep while it's paused, so look at the clock again soon.
        inner = live
            .0
            .wake
            .wait_timeout(inner, Duration::from_secs(15))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    let replaced = inner.session.is_some();
    let position = inner.position_ms / 1000;
    drop(inner);
    if !replaced {
        // Leave out the changes the forecast had planned.
        if let Some((id, mix)) = last {
            send(&state, id, scape::heard(&mix, position));
        }
        let _ = app.emit("weather-live", None::<Status>);
    }
}

fn send(state: &AppState, id: i64, mix: Mix) {
    if mix.validate().is_ok() {
        state
            .playback()
            .send(tonearm_engine::Command::PreviewAmbient {
                id: id.to_string(),
                mix: Some(Box::new(mix)),
            });
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Start {
    version: u64,
    device: bool,
    latitude: Option<f64>,
    longitude: Option<f64>,
    listening: Listening,
}

/// Checks the weather once and makes the track. Updates begin when it plays.
#[tauri::command]
pub async fn weather_live_start(app: tauri::AppHandle, request: Start) -> Result<Value, String> {
    let handle = app.clone();
    crate::blocking(app, move |state| {
        let check = || {
            if crate::weather::allowed(state, request.version, request.device, false) {
                Ok(())
            } else {
                Err("The weather isn’t allowed, or the app is offline.".to_owned())
            }
        };
        check()?;
        let place = crate::weather::location(request.device, request.latitude, request.longitude)
            .ok_or("This device didn’t give a location. Search for a town instead.")?;
        check()?;
        let outlook = tonearm_client::weather::outlook(place.0, place.1)
            .ok_or("The weather isn’t available right now. Try again in a moment.")?;
        check()?;
        let time = now();
        let mut session = Session {
            id: 0,
            take: crate::ambient::next_take(),
            device: request.device,
            place,
            listening: request.listening,
            outlook,
            asked: time,
            planned: time,
            failed: false,
            mix: Mix::default(),
            loaded: false,
            playing: false,
            position_ms: 0,
            jump: true,
            changed: false,
        };
        let preset = |mix| Preset {
            name: TITLE.into(),
            mix,
        };
        let track = preset(session.plan(time)).checked()?;
        session.id = state
            .device
            .remember_ambient(&track)
            .map_err(|e| e.to_string())?;
        let id = session.id;
        let status = session.status(time);
        // For outputs where the weather isn't allowed: a mild day anywhere.
        let mild = Sky {
            code: 1,
            temperature: 16.,
            precipitation: 0.,
            wind: 8.,
            gusts: 14.,
        };
        let plain = preset(scape::scape(mild, Part::Day, request.listening));
        let track = crate::ambient::metadata(id, track)?;
        let live = state.weather.live.clone();
        let generation = live.install(session);
        // Consent can go away while this ran. Revoking ends only an installed session.
        if let Err(e) = check() {
            live.stop();
            return Err(e);
        }
        std::thread::Builder::new()
            .name("weather".into())
            .spawn(move || run(&handle, &live, generation))
            .map_err(|e| e.to_string())?;
        Ok(json!({"track":track,"plain":plain,"status":status}))
    })
    .await
}

#[tauri::command]
pub fn weather_live_get(state: tauri::State<'_, AppState>) -> Option<Status> {
    state
        .weather
        .live
        .lock()
        .session
        .as_ref()
        .map(|s| s.status(now()))
}

/// Outside or by the window, heard within two minutes.
#[tauri::command]
pub fn weather_live_listen(
    state: tauri::State<'_, AppState>,
    listening: Listening,
) -> Option<Status> {
    let live = &state.weather.live;
    let mut inner = live.lock();
    let session = inner.session.as_mut()?;
    session.changed |= session.listening != listening;
    session.listening = listening;
    let status = session.status(now());
    live.0.wake.notify_all();
    Some(status)
}

/// Asks again right away, for where the device is now if it follows that.
#[tauri::command]
pub async fn weather_live_refresh(
    app: tauri::AppHandle,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Result<(), String> {
    crate::blocking(app, move |state| {
        let live = &state.weather.live;
        let generation = live.lock().generation;
        let place = if live.uses_device() {
            let place = crate::weather::location(true, latitude, longitude)
                .ok_or("This device didn’t give a location. It still follows the last one.")?;
            Some(place)
        } else {
            None
        };
        let mut inner = live.lock();
        if inner.generation == generation
            && let Some(s) = inner.session.as_mut()
        {
            s.place = place.unwrap_or(s.place);
            s.asked = 0;
            live.0.wake.notify_all();
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn weather_live_stop(state: tauri::State<'_, AppState>) {
    state.weather.live.stop();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let sky = |code| Sky {
            code,
            temperature: 14.,
            precipitation: 3.,
            wind: 10.,
            gusts: 20.,
        };
        // 21 June 2026, 10:00 UTC.
        let at = 1_782_036_000;
        let mut s = Session {
            id: -5,
            take: 3,
            device: true,
            place: (52.5, 13.4),
            listening: Listening::Outside,
            outlook: Outlook {
                at,
                now: sky(1),
                hours: (1..13)
                    .map(|h| (at + h * 3600, sky(if h == 2 { 63 } else { 1 })))
                    .collect(),
            },
            asked: at,
            planned: at,
            failed: false,
            mix: Mix::default(),
            loaded: false,
            playing: false,
            position_ms: 0,
            jump: true,
            changed: false,
        };
        s.plan(at);
        s
    }
    fn track(id: &str) -> PlayerEvent {
        PlayerEvent::Track {
            index: 0,
            id: id.into(),
        }
    }

    #[test]
    fn asks_only_while_its_own_track_plays() {
        let live = Live::default();
        let s = session();
        let later = s.asked + 24 * 3600;
        live.install(s);
        let wants = || {
            let inner = live.lock();
            let s = inner.session.as_ref().unwrap();
            (s.wants_weather(later), s.wants_plan(later))
        };
        assert_eq!(wants(), (false, false));
        live.event(&track("-5"));
        live.event(&PlayerEvent::State { state: "playing" });
        assert_eq!(wants(), (true, true));
        live.event(&PlayerEvent::State { state: "paused" });
        assert_eq!(wants(), (false, false));
        live.event(&PlayerEvent::State { state: "playing" });
        live.event(&track("12"));
        assert_eq!(wants(), (false, false));
        live.stop();
        assert!(live.lock().session.is_none());
    }

    #[test]
    fn follows_the_forecast_without_a_connection_and_restarts_with_the_weather_of_now() {
        let mut s = session();
        let start = s.asked;
        assert!(s.mix.timeline.iter().any(|cue| cue.mix.rain > 0));
        assert!(s.mix.timeline.iter().all(|cue| cue.mix.settings.seed == 3));
        // The next copy of the track begins in the rain.
        s.jump = true;
        s.position_ms = 0;
        let rain = s.plan(start + 5400);
        rain.validate().unwrap();
        assert!(rain.rain > 0);
        assert_eq!(rain.timeline[0].mix.rain, 0);
        // A correction while it plays starts from what is heard.
        s.position_ms = 60_000;
        s.changed = true;
        s.listening = Listening::Window;
        let inside = s.plan(start + 5460);
        assert_eq!(inside.rain, rain.rain);
        assert_eq!(inside.timeline[0].at_sec, 180);
    }

    #[test]
    fn nothing_the_screen_or_the_queue_gets_has_the_place() {
        let s = session();
        for text in [
            json!(s.status(s.asked)).to_string(),
            json!(s.mix).to_string(),
        ] {
            assert!(!text.contains("latitude") && !text.contains("52.5") && !text.contains("13.4"));
        }
    }
}

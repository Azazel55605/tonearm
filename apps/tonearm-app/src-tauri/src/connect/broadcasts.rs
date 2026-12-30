//! A scheduled station has a server clock but no controlling listener. Keep
//! the rolling window in the native player, even while the webview sleeps.
use crate::{AppState, playback};
use serde::Deserialize;
use serde_json::Value;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tonearm_cast::{Snapshot, State};
use tonearm_client::{Client, ClientError};
use tonearm_engine::{Command, QueueEdit, Repeat};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Live {
    server_time_ms: u64,
    queue: Vec<Slot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slot {
    start_ms: u64,
    end_ms: u64,
    track: Value,
}

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
enum Update {
    Start,
    Upcoming,
    Nothing,
}

impl Live {
    fn adjust(&mut self, transit: Duration) -> Result<(), String> {
        self.server_time_ms = self
            .server_time_ms
            .saturating_add(u64::try_from(transit.as_millis()).unwrap_or_default());
        self.queue.retain(|t| t.end_ms > self.server_time_ms);
        let first = self.queue.first().ok_or("This programme is off air.")?;
        if first.start_ms > self.server_time_ms
            || self.queue.len() > 6
            || self
                .queue
                .iter()
                .any(|t| t.start_ms >= t.end_ms || t.track["id"].as_i64().is_none_or(|id| id <= 0))
            || self.queue.windows(2).any(|p| p[0].end_ms != p[1].start_ms)
        {
            return Err("Invalid programme from the server.".into());
        }
        Ok(())
    }

    fn position(&self) -> u64 {
        self.server_time_ms - self.queue[0].start_ms
    }

    fn update(&self, s: &Snapshot, previous: Option<&Live>) -> Update {
        let now = &self.queue[0];
        let Some(old) = previous else {
            return Update::Start;
        };
        let same = |a: &Slot, b: &Slot| {
            a.start_ms == b.start_ms && a.end_ms == b.end_ms && a.track["id"] == b.track["id"]
        };
        if s.state != State::Playing
            || s.queue.get(s.index).copied() != now.track["id"].as_i64()
            || s.position_ms.abs_diff(self.position()) > 1500
            || !old.queue.iter().any(|t| same(now, t))
        {
            return Update::Start;
        }
        if old.queue.len() == self.queue.len()
            && old.queue.iter().zip(&self.queue).all(|(a, b)| same(a, b))
        {
            Update::Nothing
        } else {
            Update::Upcoming
        }
    }

    fn delay(&self) -> Duration {
        // Recheck near the end for late requests, then just after the transition
        // to allow for the output buffer. A programme can also be edited live.
        let left = self.queue[0].end_ms - self.server_time_ms;
        Duration::from_millis(if left > 3000 {
            (left - 2000).min(15_000)
        } else {
            left.saturating_add(350)
        })
    }
}

struct Listener {
    id: String,
    client: Client,
    ticket: u64,
    cancel: std::sync::Arc<tokio::sync::Notify>,
}

impl Listener {
    fn valid(&self, s: &AppState) -> bool {
        s.playback().current_ticket(self.ticket)
            && !s.cast_system.active()
            && s.server
                .client()
                .is_ok_and(|c| c.token() == self.client.token())
    }

    async fn read(&self) -> Result<Live, ClientError> {
        let c = self.client.clone();
        let path = format!("broadcasts/{}/live", self.id);
        tokio::task::spawn_blocking(move || {
            let sent = Instant::now();
            let reply = c.get_json(&path)?;
            let mut live: Live =
                serde_json::from_value(reply).map_err(|e| ClientError::Decode(e.to_string()))?;
            live.adjust(sent.elapsed() / 2)
                .map_err(ClientError::Decode)?;
            Ok(live)
        })
        .await
        .map_err(|e| ClientError::Decode(e.to_string()))?
    }

    async fn apply(
        &self,
        app: &AppHandle,
        live: &Live,
        previous: Option<&Live>,
    ) -> Result<(), String> {
        let s = app.state::<AppState>();
        let _serial = s.connect.serial.lock().await;
        if !self.valid(&s) {
            return Err("Playback changed.".into());
        }
        let current = s.connect.snapshot();
        let update = live.update(&current, previous);
        if update == Update::Nothing {
            return Ok(());
        }
        if previous.is_some() && current.state == State::Paused {
            return Err("The player paused.".into());
        }
        if s.playback().output() == playback::SILENT {
            return Err("Choose an audio output first.".into());
        }
        #[cfg(target_os = "android")]
        if previous.is_none() {
            crate::android::cancel_car();
        }
        let rows: Vec<_> = live.queue.iter().map(|t| t.track.clone()).collect();
        let mut items = super::prepare_rows(&s, Some(app), &rows, update == Update::Start)?;
        for ((track, _), slot) in items.iter_mut().zip(&live.queue) {
            // Cut at the next programme, relative to the CUE offset.
            let span = slot.end_ms - slot.start_ms;
            if slot.track["durationMs"]
                .as_u64()
                .is_some_and(|ms| ms > span)
            {
                track.end_ms = Some(track.start_ms.saturating_add(span));
            }
        }
        let queue = playback::to_specs(items);
        let cmd = if update == Update::Upcoming {
            Command::Programme {
                index: current.index,
                queue,
            }
        } else {
            Command::Restore {
                continuation: None,
                edit: QueueEdit::External,
                expected: None,
                queue,
                index: 0,
                position_ms: live.position(),
                play: true,
                shuffle: false,
                repeat: Repeat::Off,
                mirror: true,
                deadline: Instant::now() + Duration::from_secs(10),
            }
        };
        let before = s.connect.lock().failures;
        let mut receipt = s.connect.applied.subscribe();
        let fence = s
            .connect
            .next_fence
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        {
            let mut player = s.playback();
            if !player.current_ticket(self.ticket) || s.cast_system.active() {
                return Err("Playback changed.".into());
            }
            player.tune(self.ticket, self.id.clone(), self.cancel.clone(), cmd);
            player.send(Command::Fence(fence));
        }
        tokio::time::timeout(Duration::from_secs(12), receipt.wait_for(|&v| v == fence))
            .await
            .map_err(|_| "The audio output timed out.")?
            .map_err(|_| "The player stopped.")?;
        let state = s.connect.lock();
        if state.failures != before {
            return Err(state.last_error.clone());
        }
        Ok(())
    }

    async fn follow(self, app: AppHandle, mut previous: Live) {
        let s = app.state::<AppState>();
        let mut retries = 0;
        loop {
            let wait = if retries == 0 {
                previous.delay()
            } else {
                Duration::from_secs(2)
            };
            tokio::select! {
                ()=self.cancel.notified()=>break,
                ()=tokio::time::sleep(wait)=>{}
            }
            if !self.valid(&s) {
                let player = s.playback();
                if player.current_ticket(self.ticket) {
                    player.send(Command::Stop);
                }
                break;
            }
            let response = tokio::select! {
                ()=self.cancel.notified()=>break,
                response=self.read()=>response,
            };
            let message = match response {
                Err(ClientError::Network(_)) if retries < 2 => {
                    retries += 1;
                    continue;
                }
                Err(e) => e.to_string(),
                Ok(live) => match self.apply(&app, &live, Some(&previous)).await {
                    Ok(()) => {
                        previous = live;
                        retries = 0;
                        continue;
                    }
                    Err(e) => e,
                },
            };
            let player = s.playback();
            if player.current_ticket(self.ticket) {
                player.send(Command::Stop);
                drop(player);
                let _ = app.emit("broadcast-error", message);
            }
            break;
        }
        let _ = app.emit("broadcast-changed", ());
    }
}

#[tauri::command]
pub(crate) fn broadcast_get(state: tauri::State<'_, AppState>) -> Option<String> {
    state.playback().broadcast().map(str::to_owned)
}

#[tauri::command]
pub(crate) async fn broadcast_join(app: AppHandle, id: String) -> Result<(), String> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid station.".into());
    }
    let s = app.state::<AppState>();
    if s.cast_system.active() || s.connect.mirroring() {
        return Err("Choose this player and leave any listening room first.".into());
    }
    let station = Listener {
        id,
        client: s.server.client()?,
        ticket: s.playback().radio_ticket(),
        cancel: std::sync::Arc::default(),
    };
    let live = station.read().await.map_err(|e| e.to_string())?;
    if let Err(e) = station.apply(&app, &live, None).await {
        let player = s.playback();
        if player.current_ticket(station.ticket) {
            player.radio_ticket();
        }
        return Err(e);
    }
    let _ = app.emit("broadcast-changed", ());
    tauri::async_runtime::spawn(station.follow(app, live));
    Ok(())
}

#[tauri::command]
pub(crate) fn broadcast_leave(app: AppHandle) {
    let s = app.state::<AppState>();
    let player = s.playback();
    if player.broadcast().is_some() {
        player.send(Command::Stop);
    } else {
        player.radio_ticket();
    }
    drop(player);
    let _ = app.emit("broadcast-changed", ());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn transit_advances_to_next_slot_and_drift_or_requests_choose_correct_update() {
        let make = |next| {
            json!({"serverTimeMs":11950,"queue":[
            {"track":{"id":7},"startMs":2000,"endMs":12000},
            {"track":{"id":9},"startMs":12000,"endMs":42000},
            {"track":{"id":next},"startMs":42000,"endMs":52000}]})
        };
        let mut live: Live = serde_json::from_value(make(1)).unwrap();
        let old: Live = serde_json::from_value(make(2)).unwrap();
        live.adjust(Duration::from_millis(100)).unwrap();
        assert_eq!(live.position(), 50);
        let mut s = Snapshot {
            state: State::Playing,
            queue: vec![9, 1],
            position_ms: 300,
            ..Snapshot::default()
        };
        assert_eq!(live.update(&s, None), Update::Start);
        assert_eq!(live.update(&s, Some(&old)), Update::Upcoming);
        assert_eq!(live.update(&s, Some(&live)), Update::Nothing);
        s.position_ms = 4000;
        assert_eq!(live.update(&s, Some(&live)), Update::Start);
    }
}

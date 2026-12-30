//! Runtime schedules use local wall time. Claim occurrences on disk first so
//! a restart, skipped run or the autumn clock change can't replay them.
use super::{
    AppHandle, AppState, Emitter, Library, Manager, Reason, account, blocking, changed, read,
    route, run,
    store::{Binding, Schedule},
    update,
};
use chrono::{Datelike, Timelike};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Wait,
    Missed,
    Run,
}

fn slot(b: &mut Binding, now: &chrono::DateTime<impl chrono::TimeZone>) -> Slot {
    match &b.setup.schedule {
        Some(Schedule::Once { at_ms }) if now.timestamp_millis() >= *at_ms => {
            let late = now.timestamp_millis().saturating_sub(*at_ms);
            b.setup.schedule = None;
            if late < 60_000 {
                Slot::Run
            } else {
                Slot::Missed
            }
        }
        Some(Schedule::Weekly { days, minute }) => {
            let day = now.date_naive().num_days_from_ce();
            if b.last_day != Some(day)
                && u32::from(*minute) == now.hour() * 60 + now.minute()
                && days
                    .iter()
                    .any(|d| u32::from(*d) == now.weekday().number_from_monday())
            {
                b.last_day = Some(day);
                Slot::Run
            } else {
                Slot::Wait
            }
        }
        _ => Slot::Wait,
    }
}

fn claim(lib: &mut Library, now: &chrono::DateTime<impl chrono::TimeZone>) -> Option<String> {
    let mut due = None;
    for scene in &lib.catalog.scenes {
        if let Some(b) = lib.bindings.get_mut(&scene.id) {
            let once = matches!(b.setup.schedule, Some(Schedule::Once { .. }));
            let result = slot(b, now);
            if once && result != Slot::Wait {
                lib.version += 1;
            }
            if result == Slot::Run && due.is_none() {
                due = Some(scene.id.clone());
            }
        }
    }
    due
}

#[derive(Clone, Copy)]
enum Presence {
    Here,
    Lost(Instant),
    Away,
    Settling(Instant),
}
impl Presence {
    // A profile switch can briefly withdraw an Android port. An ambiguous
    // identity is never a disconnect or a fresh arrival.
    fn observe(&mut self, count: usize, now: Instant) -> bool {
        let mut fire = false;
        *self = match (*self, count) {
            (Self::Here, 0) => Self::Lost(now),
            (Self::Lost(t), 0) if now.duration_since(t) >= Duration::from_secs(5) => Self::Away,
            (Self::Settling(_) | Self::Away, 0) => Self::Away,
            (state, 0) => state,
            (Self::Away, 1) => Self::Settling(now),
            (Self::Settling(t), 1) if now.duration_since(t) >= Duration::from_secs(2) => {
                fire = true;
                Self::Here
            }
            (Self::Settling(t), 1) => Self::Settling(t),
            _ => Self::Here,
        };
        fire
    }
}

#[derive(Default)]
struct Devices {
    watched: BTreeMap<String, Presence>,
}

impl Devices {
    fn observe(&mut self, s: &AppState, lib: &Library) -> Option<String> {
        self.watched.retain(|key, _| {
            lib.bindings
                .values()
                .any(|b| b.setup.on_connect.as_ref() == Some(key))
        });
        let mut ports = None;
        let mut arrival = None;
        for (id, b) in &lib.bindings {
            let Some(key) = &b.setup.on_connect else {
                continue;
            };
            let count = ports
                .get_or_insert_with(|| route::ports(s))
                .iter()
                .filter(|p| p.key.as_ref() == Some(key))
                .count();
            let state = self.watched.entry(key.clone()).or_insert(if count == 0 {
                Presence::Away
            } else {
                Presence::Here
            });
            if state.observe(count, Instant::now()) && arrival.is_none() {
                arrival = Some(id.clone());
            }
        }
        arrival
    }

    fn pending(&self) -> bool {
        self.watched
            .values()
            .any(|v| matches!(v, Presence::Lost(_) | Presence::Settling(_)))
    }
}

#[cfg(target_os = "android")]
async fn shortcuts(app: &AppHandle, owner: &str, lib: &Library) -> bool {
    let entries: Vec<_> = lib
        .catalog
        .scenes
        .iter()
        .filter_map(|row| {
            let b = lib.bindings.get(&row.id)?;
            if !b.setup.shortcut {
                return None;
            }
            Some(serde_json::json!({"name":row.name,"token":b.token.as_deref()?}))
        })
        .collect();
    crate::android::scene_shortcuts(&serde_json::Value::Array(entries).to_string());
    let Some(token) = crate::android::take_scene() else {
        return false;
    };
    if let Some((id, _)) = lib
        .bindings
        .iter()
        .find(|(_, b)| b.setup.shortcut && b.token.as_ref() == Some(&token))
    {
        let state = app.state::<AppState>();
        if lib.find(id).is_ok_and(|scene| {
            matches!(
                scene.target,
                super::Target::Local | super::Target::Current | super::Target::Output
            ) && scene.transport == Some(tonearm_core::scenes::Transport::Play)
        }) && !state.cast_system.active()
            && state.connect.snapshot().queue.is_empty()
        {
            // The launcher can start the native runner before the webview
            // asks for the last paused queue. Recovery itself is guarded.
            let _ = crate::connect::sessions::sessions_recover(app.clone()).await;
        }
        let _ = run(app, owner, id, lib.version, Reason::Shortcut).await;
    } else {
        let _ = app.emit(
            "scene-error",
            "This shortcut is no longer available. Choose the scene again.",
        );
    }
    true
}

async fn scheduled(app: &AppHandle, owner: &str, lib: &mut Library) -> Result<(), String> {
    let now = chrono::Local::now();
    if !lib
        .bindings
        .values()
        .any(|b| slot(&mut b.clone(), &now) != Slot::Wait)
    {
        return Ok(());
    }
    let who = owner.to_owned();
    let version = lib.version;
    let (due, next) = blocking(app.clone(), move |s| {
        update(s, &who, |disk| {
            disk.check(version)?;
            let id = claim(disk, &now);
            Ok((id, disk.clone()))
        })
    })
    .await?;
    *lib = next;
    changed(app);
    if let Some(id) = due {
        let _ = run(app, owner, &id, lib.version, Reason::Schedule).await;
    }
    Ok(())
}

// An idle device trigger sleeps until the native inventory changes. Weekly
// alarms only need a check on minute boundaries, even on a locked phone.
fn next_check(lib: &Library, settling: bool, now: i64) -> Option<Duration> {
    if settling {
        return Some(Duration::from_secs(1));
    }
    lib.bindings
        .values()
        .filter_map(|b| {
            let delay = match b.setup.schedule.as_ref()? {
                Schedule::Weekly { .. } => 60_000 - now.rem_euclid(60_000),
                Schedule::Once { at_ms } => at_ms.saturating_sub(now).clamp(1, 60_000),
            };
            Some(Duration::from_millis(delay.unsigned_abs()))
        })
        .min()
}

pub async fn watch(app: AppHandle) {
    let state = app.state::<AppState>();
    // Give startup routing a chance to publish its first inventory. Treat the
    // initial list as a baseline, never as a user plugging in a headset.
    let _ = tokio::time::timeout(Duration::from_secs(3), async {
        while !state
            .scenes
            .inventory_ready
            .load(std::sync::atomic::Ordering::Acquire)
        {
            state.scenes.refresh.notified().await;
        }
    })
    .await;
    let mut devices = Devices::default();
    let mut previous = String::new();
    loop {
        let owner = account(&state);
        if previous != owner {
            devices = Devices::default();
            previous.clone_from(&owner);
        }
        let who = owner.clone();
        let mut lib = match blocking(app.clone(), move |s| read(s, &who)).await {
            Ok(l) => l,
            Err(e) => {
                let _ = app.emit("scene-error", e);
                state.scenes.refresh.notified().await;
                continue;
            }
        };
        #[cfg(target_os = "android")]
        if shortcuts(&app, &owner, &lib).await {
            continue;
        }
        loop {
            if let Some(id) = devices.observe(&state, &lib) {
                let _ = run(&app, &owner, &id, lib.version, Reason::Connection).await;
            }
            if let Err(e) = scheduled(&app, &owner, &mut lib).await {
                let _ = app.emit("scene-error", e);
            }
            let refresh = state.scenes.refresh.notified();
            let Some(delay) = next_check(
                &lib,
                devices.pending(),
                chrono::Utc::now().timestamp_millis(),
            ) else {
                refresh.await;
                break;
            };
            tokio::select! {
                ()=refresh=>break,
                ()=tokio::time::sleep(delay)=>{}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_shot_expires_and_repeated_local_hour_fires_once() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-25T02:31:00+02:00").unwrap();
        let mut b = Binding::default();
        b.setup.schedule = Some(Schedule::Once {
            at_ms: now.timestamp_millis() - 60_000,
        });
        assert_eq!(slot(&mut b, &now), Slot::Missed);
        assert!(b.setup.schedule.is_none());
        b.setup.schedule = Some(Schedule::Once {
            at_ms: now.timestamp_millis(),
        });
        assert_eq!(slot(&mut b, &now), Slot::Run);
        assert_eq!(slot(&mut b, &now), Slot::Wait);
        b.setup.schedule = Some(Schedule::Weekly {
            days: vec![7],
            minute: 151,
        });
        assert_eq!(slot(&mut b, &now), Slot::Run);
        let same_hour = chrono::DateTime::parse_from_rfc3339("2026-10-25T02:31:00+01:00").unwrap();
        assert_eq!(slot(&mut b, &same_hour), Slot::Wait);
        assert_eq!(
            slot(&mut b, &(same_hour + chrono::Duration::days(7))),
            Slot::Run
        );
    }

    #[test]
    fn transient_codec_changes_and_duplicates_cannot_rearm() {
        let mut p = Presence::Here;
        let t = Instant::now();
        for (second, count) in [
            (0, 1),
            (1, 0),
            (3, 1),
            (4, 1),
            (5, 0),
            (11, 0),
            (12, 2),
            (14, 1),
            (19, 1),
            (21, 0),
            (26, 0),
            (27, 1),
            (28, 1),
        ] {
            assert!(!p.observe(count, t + Duration::from_secs(second)));
        }
        assert!(p.observe(1, t + Duration::from_secs(29)));
        assert!(!p.observe(1, t + Duration::from_secs(35)));
    }
}

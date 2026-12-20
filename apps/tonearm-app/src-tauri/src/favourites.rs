//! The favourite tracks the web view last reported, so the Android lock screen can show and
//! change the heart while the web view sleeps.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Deserialize;
use tauri::Emitter;

use crate::AppState;

/// Sent by the web view whenever its favourites change.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reported {
    pub server: Vec<i64>,
    pub device: Vec<i64>,
    /// False without a server account: server tracks can't be changed.
    pub server_writable: bool,
}

/// The heart for one track.
#[cfg(any(target_os = "android", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Heart {
    pub on: bool,
    pub enabled: bool,
}

#[derive(Default)]
struct Inner {
    tracks: HashSet<i64>,
    pending: HashMap<i64, bool>,
    server_writable: bool,
}

#[derive(Default)]
pub struct Favourites(Mutex<Inner>);

impl Favourites {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn replace(&self, reported: Reported) {
        let mut inner = self.lock();
        inner.tracks = reported.server.into_iter().chain(reported.device).collect();
        inner.server_writable = reported.server_writable;
    }

    /// Generated mixes have no entry in the device favourites table.
    #[cfg(any(target_os = "android", test))]
    pub fn heart(&self, id: i64) -> Heart {
        let inner = self.lock();
        Heart {
            on: inner
                .pending
                .get(&id)
                .copied()
                .unwrap_or_else(|| inner.tracks.contains(&id)),
            enabled: (id < 0 || inner.server_writable) && !tonearm_core::ambient::is_local(id),
        }
    }

    /// Keep a pending tap visible through unrelated reports from the web view.
    /// Ignore a second tap on the same track until the first write has completed.
    fn begin(&self, id: i64) -> Option<bool> {
        let mut inner = self.lock();
        if tonearm_core::ambient::is_local(id)
            || (id >= 0 && !inner.server_writable)
            || inner.pending.contains_key(&id)
        {
            return None;
        }
        let on = !inner.tracks.contains(&id);
        inner.pending.insert(id, on);
        Some(on)
    }

    fn finish(&self, id: i64, saved: bool) {
        let mut inner = self.lock();
        if let Some(on) = inner.pending.remove(&id)
            && saved
        {
            if on {
                inner.tracks.insert(id);
            } else {
                inner.tracks.remove(&id);
            }
        }
    }
}

#[tauri::command]
pub(super) fn media_favourites(s: tauri::State<'_, AppState>, favourites: Reported) {
    s.favourites.replace(favourites);
    #[cfg(target_os = "android")]
    crate::android::refresh_heart();
}

/// Toggle on the native side even if the web view is asleep. The current connection
/// is captured before sending work to a blocking thread so it cannot change accounts.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub async fn toggle(s: &AppState, app: Option<tauri::AppHandle>, id: i64) -> Result<(), String> {
    let connection = (id > 0).then(|| s.server.history_connection()).flatten();
    let Some(on) = s.favourites.begin(id) else {
        return Ok(());
    };
    #[cfg(target_os = "android")]
    crate::android::refresh_heart();
    let method = if on { "PUT" } else { "DELETE" };
    let path = format!("favourites/track/{id}");
    let result = if id < 0 {
        s.device
            .listening_request(method, &path, None)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else if let Some((account, client)) = connection {
        let state = s.clone();
        tauri::async_runtime::spawn_blocking(move || {
            client
                .send_json(method, &path, None)
                .map_err(|e| e.to_string())?;
            if state
                .server
                .history_connection()
                .is_none_or(|(key, _)| key != account)
            {
                return Err("The server account changed.".into());
            }
            Ok(())
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
    } else {
        Err("Connect to a server first.".into())
    };
    s.favourites.finish(id, result.is_ok());
    if result.is_ok()
        && let Some(app) = app
    {
        let _ = app.emit("favourites", if id < 0 { "device" } else { "server" });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hearts_follow_the_reported_ids() {
        let f = Favourites::default();
        f.replace(Reported {
            server: vec![3],
            device: vec![-4],
            server_writable: false,
        });
        assert_eq!(
            f.heart(3),
            Heart {
                on: true,
                enabled: false
            }
        );
        assert_eq!(
            f.heart(-4),
            Heart {
                on: true,
                enabled: true
            }
        );
        assert_eq!(
            f.heart(5),
            Heart {
                on: false,
                enabled: false
            }
        );
        let ambient = tonearm_core::ambient::Mix::presets()[0].1.local_id();
        assert!(!f.heart(ambient).enabled);
        assert!(f.begin(ambient).is_none());
        assert_eq!(f.begin(3), None);
        assert_eq!(f.begin(-4), Some(false));
        f.finish(-4, true);
        assert!(!f.heart(-4).on);
    }

    #[test]
    fn reads_the_web_views_report() {
        let r: Reported = serde_json::from_value(serde_json::json!({
            "server": [1], "device": [], "serverWritable": true
        }))
        .unwrap();
        assert!(r.server_writable);
    }

    #[test]
    fn failed_writes_revert_and_successful_taps_survive_a_sleeping_view() {
        let f = Favourites::default();
        let report = || Reported {
            server: vec![4],
            server_writable: true,
            ..Reported::default()
        };
        f.replace(report());
        assert_eq!(f.begin(4), Some(false));
        assert_eq!(f.begin(4), None);
        f.replace(report());
        assert!(!f.heart(4).on);
        f.finish(4, false);
        assert!(f.heart(4).on);
        assert_eq!(f.begin(-4), Some(true));
        f.finish(-4, true);
        assert!(f.heart(-4).on);
        assert_eq!(f.begin(-4), Some(false));
    }
}

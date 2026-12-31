//! Optional local notifications. Only poll an opted-in account, and deliver one
//! count after a quiet interval rather than one message per file in a scan.
use crate::AppState;
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, path::Path, sync::Mutex, time::Duration};

type Cursors = BTreeMap<String, i64>;
pub(super) struct Alerts(Mutex<Cursors>);
impl Alerts {
    pub fn load(dir: &Path) -> Self {
        Self(Mutex::new(
            std::fs::read(dir.join("library-alerts.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
        ))
    }
    fn cursor(&self, key: &str) -> Option<i64> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            .copied()
    }
    fn change(
        &self,
        dir: &Path,
        key: &str,
        old: Option<i64>,
        new: Option<i64>,
    ) -> Result<(), String> {
        let mut saved = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if saved.get(key).copied() != old {
            return Err("The notification setting changed.".into());
        }
        let mut updated = saved.clone();
        if let Some(value) = new {
            updated.insert(key.to_owned(), value);
        } else {
            updated.remove(key);
        }
        crate::save_json(&dir.join("library-alerts.json"), &updated)?;
        *saved = updated;
        Ok(())
    }
}

fn account(s: &AppState, device: bool) -> Option<String> {
    if device {
        Some("device".into())
    } else {
        s.server.history_connection().map(|(key, _)| key)
    }
}

#[derive(Deserialize)]
struct Digest {
    latest: i64,
    count: u64,
}

async fn get(s: &AppState, key: &str, after: i64) -> Result<Digest, String> {
    let request = json!({"type":"digest","after":after});
    let result = if key == "device" {
        s.device
            .listening_request("POST", "personal", Some(request))
            .await
            .map_err(|e| e.to_string())?
    } else {
        let (_, client) = s
            .server
            .history_connection()
            .filter(|(k, _)| k == key)
            .ok_or("Connect to your server first.")?;
        tauri::async_runtime::spawn_blocking(move || {
            client.send_json("POST", "personal", Some(&request))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?
    };
    serde_json::from_value(result).map_err(|e| e.to_string())
}

#[tauri::command]
pub(super) async fn library_alerts(
    state: tauri::State<'_, AppState>,
    device: bool,
    enabled: Option<bool>,
) -> Result<bool, String> {
    let key = account(&state, device).ok_or("Connect to your server first.")?;
    let old = state.alerts.cursor(&key);
    let Some(enabled) = enabled else {
        return Ok(old.is_some());
    };
    let next = if enabled {
        #[cfg(target_os = "android")]
        tauri::async_runtime::spawn_blocking(|| {
            crate::android::library_tool(json!({"type":"permission"}))
        })
        .await
        .map_err(|e| e.to_string())??;
        if old.is_some() {
            return Ok(true);
        }
        Some(get(&state, &key, i64::MAX).await?.latest)
    } else {
        None
    };
    if account(&state, device).as_ref() != Some(&key) {
        return Err("The account changed.".into());
    }
    state.alerts.change(&state.config_dir, &key, old, next)?;
    Ok(enabled)
}

#[derive(Default)]
struct Pending {
    key: String,
    latest: i64,
    ticks: u8,
}
impl Pending {
    fn ready(&mut self, key: &str, d: &Digest) -> bool {
        if self.key != key {
            key.clone_into(&mut self.key);
            self.ticks = 0;
        }
        let ready = self.latest == d.latest && self.ticks > 0 || self.ticks >= 15 || d.count == 0;
        self.latest = d.latest;
        self.ticks = if ready { 0 } else { self.ticks + 1 };
        ready
    }
}

pub(super) async fn poll(s: AppState) {
    let mut pending = [Pending::default(), Pending::default()];
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        for device in [true, false] {
            let Some(key) = account(&s, device) else {
                continue;
            };
            let Some(after) = s.alerts.cursor(&key) else {
                continue;
            };
            let Ok(d) = get(&s, &key, after).await else {
                continue;
            };
            if d.latest == after || !pending[usize::from(device)].ready(&key, &d) {
                continue;
            }
            let state = s.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                if account(&state, device).as_ref() != Some(&key)
                    || state.alerts.cursor(&key) != Some(after)
                {
                    return;
                }
                if d.count > 0 && !post(device, d.count) {
                    return;
                }
                let _ = state
                    .alerts
                    .change(&state.config_dir, &key, Some(after), Some(d.latest));
            })
            .await;
        }
    }
}

fn post(device: bool, count: u64) -> bool {
    let source = if device {
        "on this device"
    } else {
        "on your server"
    };
    let tracks = if count == 1 { "track" } else { "tracks" };
    let body = format!("{count} new {tracks} {source}");
    #[cfg(target_os = "android")]
    return crate::android::library_tool(
        json!({"type":"notification","body":body,"device":device}),
    )
    .is_ok();
    #[cfg(target_os = "linux")]
    return std::process::Command::new("notify-send")
        .args(["--app-name=Tonearm", "Tonearm", &body])
        .status()
        .is_ok_and(|s| s.success());
    #[cfg(windows)]
    return toast(&body).is_ok();
    #[cfg(not(any(windows, target_os = "android", target_os = "linux")))]
    {
        let _ = body;
        false
    }
}

#[cfg(windows)]
fn toast(body: &str) -> windows::core::Result<()> {
    use windows::{
        Data::Xml::Dom::XmlDocument,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
        core::HSTRING,
    };
    let doc = XmlDocument::new()?;
    // The string contains only a numeric count and fixed labels.
    doc.LoadXml(&HSTRING::from(format!("<toast><visual><binding template=\"ToastGeneric\"><text>Tonearm</text><text>{body}</text></binding></visual></toast>")))?;
    let notice = ToastNotification::CreateToastNotification(&doc)?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
        "io.github.azazel55605.tonearm",
    ))?
    .Show(&notice)
}

#[tauri::command]
pub(super) async fn playlist_export(
    app: tauri::AppHandle,
    name: String,
    format: String,
    text: String,
) -> Result<Option<String>, String> {
    if !matches!(format.as_str(), "m3u" | "m3u8" | "xspf") || text.len() > 16 * 1024 * 1024 {
        return Err("Invalid playlist file.".into());
    }
    #[cfg(target_os = "android")]
    return crate::blocking(app, move |_| {
        let reply = crate::android::library_tool(
            json!({"type":"save","name":name,"format":format,"text":text}),
        )?;
        Ok(reply["name"].as_str().map(str::to_owned))
    })
    .await;
    #[cfg(not(target_os = "android"))]
    {
        use tauri::Manager;
        let dir = app.path().download_dir().map_err(|e| e.to_string())?;
        tauri::async_runtime::spawn_blocking(move || {
            crate::sound::save_text(&dir, &name, &text, &format)
                .map(|p| Some(p.display().to_string()))
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

#[cfg(target_os = "android")]
#[tauri::command]
pub(super) async fn playlist_open(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    crate::blocking(app, move |_| {
        crate::android::library_tool(json!({"type":"open"}))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn digest_coalesces_bulk_additions_and_scopes_settings() {
        let mut p = Pending::default();
        for latest in 1..=4 {
            assert!(!p.ready("one", &Digest { latest, count: 1 }));
        }
        assert!(!p.ready(
            "two",
            &Digest {
                latest: 4,
                count: 2
            }
        ));
        assert!(p.ready(
            "two",
            &Digest {
                latest: 4,
                count: 2
            }
        ));
        let dir = tempfile::tempdir().unwrap();
        let alerts = Alerts::load(dir.path());
        alerts.change(dir.path(), "one", None, Some(12)).unwrap();
        assert_eq!(Alerts::load(dir.path()).cursor("one"), Some(12));
        assert_eq!(alerts.cursor("two"), None);
        alerts.change(dir.path(), "one", Some(12), None).unwrap();
        assert!(
            alerts
                .change(dir.path(), "one", Some(12), Some(14))
                .is_err()
        );
    }
}

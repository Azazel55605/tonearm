//! News about new versions, off until someone turns it on. The app asks
//! GitHub at most once a day and never downloads or installs anything.
use crate::{blocking, save_json};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tonearm_client::release;

const FILE: &str = "updates.json";
const DAY: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    enabled: bool,
    /// Seconds since 1970, also after a failed attempt.
    asked_at: u64,
    latest: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Updates {
    enabled: bool,
    current: String,
    /// The newest version, only when it's newer than this one.
    available: Option<String>,
    /// Its page on GitHub.
    url: String,
    /// Whether any version has been looked up yet.
    checked: bool,
}

fn load(dir: &Path) -> Saved {
    std::fs::read(dir.join(FILE))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

impl Saved {
    /// A clock set back must not stop the checks for good.
    fn due(&self, now: u64) -> bool {
        self.enabled && (now < self.asked_at || now - self.asked_at >= DAY)
    }

    fn report(self, current: String) -> Updates {
        let checked = self.latest.is_some();
        let available = self
            .latest
            .filter(|latest| release::parse(latest) > release::parse(&current))
            .filter(|_| self.enabled);
        let url = available.as_ref().map_or_else(
            || release::RELEASES.to_owned(),
            |version| format!("{}tag/v{version}", release::RELEASES),
        );
        Updates {
            enabled: self.enabled,
            current,
            available,
            url,
            checked,
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

/// The last known answer. Asks again when it's a day old, or right away with
/// `ask`. Does nothing while the setting is off or the app is in offline mode.
#[tauri::command]
pub(crate) async fn updates_get(app: tauri::AppHandle, ask: bool) -> Result<Updates, String> {
    let current = app.package_info().version.to_string();
    blocking(app, move |state| {
        let mut saved = load(&state.config_dir);
        let offline = state.server.info().is_some_and(|s| s.offline_mode);
        if offline && ask && saved.enabled {
            return Err("Turn off offline mode to look for a new version.".into());
        }
        let now = now();
        if saved.enabled && !offline && (ask || saved.due(now)) {
            let found = release::latest();
            // Someone may have turned it off while GitHub was answering.
            saved = load(&state.config_dir);
            if saved.enabled {
                saved.asked_at = now;
                let failed = found.is_err();
                if let Ok(version) = found {
                    saved.latest = Some(version);
                }
                save_json(&state.config_dir.join(FILE), &saved)?;
                if failed && ask {
                    return Err("Couldn't look for a new version. Try again later.".into());
                }
            }
        }
        Ok(saved.report(current))
    })
    .await
}

#[tauri::command]
pub(crate) async fn updates_set(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    blocking(app, move |state| {
        // Forget what GitHub said when it's turned off.
        let saved = Saved {
            enabled,
            ..Saved::default()
        };
        save_json(&state.config_dir.join(FILE), &saved)
    })
    .await
}

/// The version of the connected server, or null without one.
#[tauri::command]
pub(crate) async fn server_version(app: tauri::AppHandle) -> Result<Option<String>, String> {
    blocking(app, |state| state.server.version()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(enabled: bool, asked_at: u64, latest: Option<&str>) -> Saved {
        Saved {
            enabled,
            asked_at,
            latest: latest.map(Into::into),
        }
    }

    #[test]
    fn nothing_is_asked_until_it_is_turned_on_and_then_once_a_day() {
        assert!(!Saved::default().due(u64::MAX));
        assert!(saved(true, 0, None).due(DAY));
        assert!(!saved(true, 1_000, None).due(1_000 + DAY - 1));
        assert!(saved(true, 1_000, None).due(1_000 + DAY));
        assert!(saved(true, 5_000, None).due(1_000));
    }

    #[test]
    fn only_a_newer_version_is_news() {
        let report = |on, latest| saved(on, 1, latest).report("0.2.0".into());
        assert_eq!(
            report(true, Some("0.2.1")).available.as_deref(),
            Some("0.2.1")
        );
        assert!(report(true, Some("0.2.1")).url.ends_with("/tag/v0.2.1"));
        for same in ["0.2.0", "0.1.9"] {
            let report = report(true, Some(same));
            assert_eq!((report.available, report.checked), (None, true));
        }
        assert_eq!(report(false, Some("0.3.0")).available, None);
        assert!(!report(true, None).checked);
    }

    #[test]
    fn a_damaged_or_missing_file_means_off() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), Saved::default());
        std::fs::write(dir.path().join(FILE), "{").unwrap();
        assert!(!load(dir.path()).enabled);
        let on = saved(true, 7, Some("0.2.0"));
        save_json(&dir.path().join(FILE), &on).unwrap();
        assert_eq!(load(dir.path()), on);
    }
}

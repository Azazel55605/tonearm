//! Sound settings: EQ presets, per-output EQ and crossfeed, and crossfade, kept in
//! `sound.json` in the app's config folder. The engine gets the current output's settings.

use std::io::ErrorKind;
use std::path::Path;
use std::sync::PoisonError;

use serde::Serialize;
use tonearm_core::sound::{EqPreset, SoundStore, builtin_presets};

use crate::AppState;

const FILE: &str = "sound.json";

/// Match the server's track details. The edge windows cannot supply a full
/// waveform or reliably describe a tempo or key change partway through.
pub(crate) fn analysis_view(
    fade: Option<&tonearm_core::smart_fade::Analysis>,
    lufs: Option<f64>,
    peak: Option<f64>,
) -> serde_json::Value {
    let Some(fade) = fade else {
        return serde_json::json!({"status":"unavailable"});
    };
    let (a, b) = (&fade.intro, &fade.outro);
    let bpm = a.bpm.filter(|n| Some(*n) == b.bpm);
    let key = a.key.as_ref().filter(|s| Some(*s) == b.key.as_ref());
    serde_json::json!({
        "status":"ready","smartFade":fade,"waveform":[], "bpm":bpm,"key":key,
        "loudnessLufs":lufs,"truePeakDb":peak,
        "dynamicRangeDb":peak.zip(lufs).map(|(p,l)| p-l),"loudnessRangeLu":null
    })
}

/// Recovers damaged settings without discarding the original file.
pub fn load(dir: &Path) -> (SoundStore, Option<String>) {
    let path = dir.join(FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return (SoundStore::default(), None),
        Err(e) => {
            return (
                SoundStore::default(),
                Some(format!("Couldn't read sound settings: {e}")),
            );
        }
    };
    if let Ok(mut store) = serde_json::from_slice::<SoundStore>(&bytes) {
        store.validate();
        return (store, None);
    }
    let mut backup = "sound.json.bad".to_owned();
    for n in 2u64.. {
        if !dir.join(&backup).exists() {
            break;
        }
        backup = format!("sound.json.bad.{n}");
    }
    let notice = match std::fs::rename(&path, dir.join(&backup)) {
        Ok(()) => format!("Sound settings were reset. The original file was kept as {backup}."),
        Err(e) => format!("Sound settings couldn't be read or moved to {backup}: {e}"),
    };
    (SoundStore::default(), Some(notice))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundView {
    store: SoundStore,
    builtins: Vec<EqPreset>,
    notice: Option<String>,
}

#[tauri::command]
pub fn sound_get(state: tauri::State<'_, AppState>) -> SoundView {
    let notice = state
        .sound_notice
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    SoundView {
        store: state.playback().sound().clone(),
        builtins: builtin_presets(),
        notice,
    }
}

/// Applies the settings to the engine now, and stores them when `save` is set (the editor
/// applies while you drag and saves when you leave it).
#[tauri::command]
pub async fn sound_set(
    app: tauri::AppHandle,
    mut store: SoundStore,
    save: bool,
) -> Result<(), String> {
    crate::blocking(app, move |state| {
        store.validate();
        let mut playback = state.playback();
        let defaults = if save {
            let defaults = state.scenes.sound_defaults(&store)?;
            crate::save_json(&state.config_dir.join(FILE), &defaults)?;
            Some(defaults)
        } else {
            None
        };
        playback.set_sound(store.clone());
        drop(playback);
        if let Some(defaults) = defaults {
            state.device.set_measurement(store.normalization.enabled());
            state.direct.apply_sound(&defaults);
        }
        Ok(())
    })
    .await
}

/// Shares an exported preset: saved to Downloads on desktop, the share sheet on Android.
#[tauri::command]
pub async fn sound_export(
    app: tauri::AppHandle,
    name: String,
    text: String,
) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        let _ = &app;
        crate::android::share_text(&name, &text)?;
        Ok(None)
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri::Manager;
        let dir = app.path().download_dir().map_err(|e| e.to_string())?;
        let path = tauri::async_runtime::spawn_blocking(move || export_file(&dir, &name, &text))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        Ok(Some(path.display().to_string()))
    }
}

/// Publish a complete preset file in Downloads without replacing any previous export.
#[cfg(any(test, not(target_os = "android")))]
fn export_file(dir: &Path, name: &str, text: &str) -> std::io::Result<std::path::PathBuf> {
    save_text(dir, name, text, "txt")
}

#[cfg(any(test, not(target_os = "android")))]
pub(super) fn save_text(
    dir: &Path,
    name: &str,
    text: &str,
    extension: &str,
) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    let stem: String = name
        .trim()
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = stem.trim_matches([' ', '.']);
    let stem = if stem.is_empty() { "EQ preset" } else { stem };
    // These names are reserved even when followed by an extension on Windows.
    let first = stem.split('.').next().unwrap_or(stem).to_ascii_uppercase();
    let reserved = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            first
                .strip_prefix(prefix)
                .is_some_and(|s| matches!(s, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
        });
    let prefix = if reserved { "_" } else { "" };
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(text.as_bytes())?;
    for n in 1.. {
        let path = if n == 1 {
            dir.join(format!("{prefix}{stem}.{extension}"))
        } else {
            dir.join(format!("{prefix}{stem} ({n}).{extension}"))
        };
        match tmp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(e.error),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), (SoundStore::default(), None));
    }

    #[test]
    fn a_broken_file_is_set_aside_with_a_notice() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sound.json"), "{not json").unwrap();
        let (store, notice) = load(dir.path());
        assert_eq!(store, SoundStore::default());
        assert!(notice.unwrap().contains("sound.json.bad"));
        assert!(dir.path().join("sound.json.bad").exists());
        assert!(!dir.path().join("sound.json").exists());
    }

    #[test]
    fn values_are_clamped_on_load() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("sound.json"),
            r#"{"crossfade":{"enabled":true,"seconds":99}}"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).0.crossfade.seconds, 15);
    }

    #[test]
    fn export_names_are_safe_and_unique() {
        let dir = tempfile::tempdir().unwrap();
        for (name, filename, content) in [
            ("HD 650 / AutoEQ", "HD 650 _ AutoEQ.txt", "first"),
            ("HD 650 / AutoEQ", "HD 650 _ AutoEQ (2).txt", "another"),
            ("  ", "EQ preset.txt", ""),
            ("CON", "_CON.txt", "third"),
        ] {
            let path = export_file(dir.path(), name, content).unwrap();
            assert_eq!(path, dir.path().join(filename));
            assert_eq!(std::fs::read_to_string(path).unwrap(), content);
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("HD 650 _ AutoEQ.txt")).unwrap(),
            "first"
        );
    }
}

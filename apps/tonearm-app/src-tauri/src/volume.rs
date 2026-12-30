//! App gain. On mobile a scene attenuates PCM without changing Android media volume.
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::Emitter;
use tonearm_engine::Command;

use crate::{AppState, playback::Playback};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(super) struct Volume {
    level: u8,
    muted: bool,
}

impl Volume {
    fn effective(self) -> u8 {
        if self.muted { 0 } else { self.level }
    }

    #[cfg(any(desktop, test))]
    fn read(dir: &Path) -> Self {
        match std::fs::read(dir.join("volume.json")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self {
                level: 100,
                muted: false,
            },
            // A damaged preference must not unexpectedly turn up a direct DAC.
            data => data
                .ok()
                .and_then(|d| serde_json::from_slice::<Self>(&d).ok())
                .filter(|v| v.level <= 100)
                .unwrap_or(Self {
                    level: 0,
                    muted: true,
                }),
        }
    }

    #[cfg(any(desktop, test))]
    fn updated(self, level: Option<u8>, muted: Option<bool>) -> Result<Self, String> {
        let level = level.unwrap_or(self.level);
        if level > 100 {
            return Err("Volume must be between 0 and 100.".into());
        }
        Ok(Self {
            level,
            muted: muted.unwrap_or(self.muted),
        })
    }
}

#[derive(Clone, Copy)]
struct Gain {
    volume: Volume,
    ceiling: u8,
    original: Option<u8>,
}
impl Gain {
    #[cfg(any(desktop, test))]
    fn adjust(&mut self, level: Option<u8>, muted: Option<bool>) -> Result<Volume, String> {
        let mut next = self.volume.updated(level, muted)?;
        next.level = next.level.min(self.ceiling);
        if level.is_some() {
            self.original = None;
        }
        Ok(next)
    }
}
pub(super) struct AppVolume(Mutex<Gain>);
impl AppVolume {
    pub fn start(dir: &Path, playback: &Playback) -> Self {
        #[cfg(desktop)]
        let volume = Volume::read(dir);
        #[cfg(not(desktop))]
        let volume = {
            let _ = dir;
            Volume {
                level: 100,
                muted: false,
            }
        };
        playback.send(Command::SetVolume(volume.effective()));
        Self(Mutex::new(Gain {
            volume,
            ceiling: 100,
            original: None,
        }))
    }
    pub fn get(&self) -> Volume {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).volume
    }
    pub fn scene(
        &self,
        app: &tauri::AppHandle,
        s: &AppState,
        level: Option<u8>,
        ceiling: Option<u8>,
    ) -> Volume {
        let mut gain = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let old = gain.volume;
        gain.ceiling = ceiling.unwrap_or(100);
        gain.original = Some(old.level);
        gain.volume.level = level.unwrap_or(old.level).min(gain.ceiling);
        s.playback()
            .send(Command::SetVolume(gain.volume.effective()));
        let _ = app.emit("volume-changed", gain.volume);
        old
    }
    pub fn restore(&self, app: &tauri::AppHandle, s: &AppState, old: Volume) {
        let mut gain = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        gain.ceiling = 100;
        if gain.original.take().is_some() {
            gain.volume.level = old.level;
        }
        s.playback()
            .send(Command::SetVolume(gain.volume.effective()));
        let _ = app.emit("volume-changed", gain.volume);
    }
}

#[cfg(desktop)]
#[tauri::command]
pub(super) async fn volume_get(state: tauri::State<'_, AppState>) -> Result<Volume, String> {
    Ok(state.volume.get())
}

/// Preview with save=false while dragging. Commit on release, including a
/// release at the same value as the last preview. Mute preserves the level.
#[cfg(desktop)]
#[tauri::command]
pub(super) async fn volume_set(
    app: tauri::AppHandle,
    level: Option<u8>,
    muted: Option<bool>,
    save: Option<bool>,
) -> Result<Volume, String> {
    crate::blocking(app.clone(), move |s| {
        let mut current = s.volume.0.lock().unwrap_or_else(PoisonError::into_inner);
        if s.cast_system.active() {
            return Err("Use the selected receiver’s volume control.".into());
        }
        let next = current.adjust(level, muted)?;
        if current.volume != next {
            s.playback().send(Command::SetVolume(next.effective()));
            current.volume = next;
            let _ = app.emit("volume-changed", next);
        }
        if save.unwrap_or(true) {
            let saved = Volume {
                level: current.original.unwrap_or(next.level),
                ..next
            };
            crate::save_json(&s.config_dir.join("volume.json"), &saved)?;
        }
        Ok(next)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_controls_cannot_exceed_a_scene_ceiling() {
        let mut gain = Gain {
            volume: Volume {
                level: 15,
                muted: true,
            },
            ceiling: 25,
            original: Some(50),
        };
        assert_eq!(
            gain.adjust(Some(88), None).unwrap(),
            Volume {
                level: 25,
                muted: true
            }
        );
        assert!(gain.original.is_none());
        gain.ceiling = 0;
        assert_eq!(gain.adjust(Some(100), Some(false)).unwrap().effective(), 0);
    }
    #[test]
    fn mute_preserves_the_level_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let v = Volume::read(dir.path());
        assert_eq!(v.effective(), 100);
        assert!(v.updated(Some(101), None).is_err());
        let muted = v.updated(Some(43), Some(true)).unwrap();
        assert_eq!(muted.effective(), 0);
        let file = dir.path().join("volume.json");
        crate::save_json(&file, &muted).unwrap();
        let restored = Volume::read(dir.path());
        assert_eq!(restored, muted);
        assert_eq!(restored.updated(None, Some(false)).unwrap().effective(), 43);
        std::fs::write(&file, b"broken").unwrap();
        assert_eq!(Volume::read(dir.path()).effective(), 0);
    }
}

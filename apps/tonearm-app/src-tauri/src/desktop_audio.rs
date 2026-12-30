//! Local desktop outputs. The inventory is read off the UI thread; settings key off
//! an ALSA card name, PipeWire node name, or Windows endpoint ID, never a list index.
use crate::{
    AppState,
    playback::{self, OutputDevice, SILENT},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{Emitter, Manager};
use tonearm_engine::{
    AudioOutput, OutputRequest, OutputSession,
    process::{Capabilities, STANDARD_RATES},
};

pub struct RateLimit {
    pub output: Box<dyn AudioOutput>,
    pub limit: u32,
}
impl AudioOutput for RateLimit {
    fn supports_surround(&self, channels: u16) -> bool {
        self.output.supports_surround(channels)
    }

    fn open(&mut self, r: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
        if r.format.sample_rate > self.limit {
            return Err(tonearm_core::Error::UnsupportedFormat(format!(
                "This device profile limits playback to {} Hz.",
                self.limit
            )));
        }
        self.output.open(r)
    }
    fn capabilities(&mut self, channels: u16) -> Option<Capabilities> {
        let mut caps = self
            .output
            .capabilities(channels)
            .unwrap_or_else(|| Capabilities {
                rates: STANDARD_RATES.to_vec(),
                int_bits: vec![16, 24, 32],
                float: true,
            });
        caps.rates.retain(|r| *r <= self.limit);
        Some(caps)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Preferences {
    // Most recently selected route first. Selecting shared after exclusive updates that endpoint.
    order: Vec<String>,
    limits: BTreeMap<String, u32>,
}
fn key(id: &str) -> &str {
    id.strip_prefix("wasapi:exclusive:")
        .or_else(|| id.strip_prefix("wasapi:shared:"))
        .unwrap_or(id)
}
fn named(id: &str) -> bool {
    id.starts_with("pw:node:")
        || id.starts_with("hw:")
        || id.starts_with("wasapi:exclusive:")
        || id.starts_with("wasapi:shared:")
}

pub struct DesktopAudio {
    path: PathBuf,
    prefs: Preferences,
    pub list: Vec<OutputDevice>,
    initialized: bool,
}
impl DesktopAudio {
    pub fn load(dir: &Path, last: &str) -> Self {
        let path = dir.join("desktop-audio.json");
        let mut prefs: Preferences = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if prefs.order.is_empty() && named(last) {
            prefs.order.push(last.into());
        }
        Self {
            path,
            prefs,
            list: vec![],
            initialized: false,
        }
    }
    pub fn limit(&self, id: &str) -> u32 {
        *self.prefs.limits.get(key(id)).unwrap_or(&0)
    }
    pub fn configure(&mut self, id: &str, limit: Option<u32>) -> Result<(), String> {
        if !self.list.iter().any(|d| d.id == id) {
            return Err("This output has disconnected.".into());
        }
        let mut next = self.prefs.clone();
        if let Some(rate) = limit {
            if rate != 0 && !STANDARD_RATES.contains(&rate) {
                return Err("Unsupported sample rate limit.".into());
            }
            next.limits.insert(key(id).into(), rate);
        } else if named(id) {
            next.order.retain(|route| key(route) != key(id));
            next.order.insert(0, id.into());
        }
        crate::save_json(&self.path, &next)?;
        self.prefs = next;
        Ok(())
    }

    /// Returns a new local route and whether the previous endpoint disappeared.
    fn update(&mut self, list: Vec<OutputDevice>, current: &str) -> Option<(String, bool)> {
        let previous = std::mem::replace(&mut self.list, list);
        let first = !std::mem::replace(&mut self.initialized, true);
        if current == SILENT {
            return None;
        }
        let present = |id: &str| self.list.iter().any(|d| d.id == id);
        let added = |id: &str| present(id) && !previous.iter().any(|d| d.id == id);
        let disconnected = named(current) && !present(current);
        if first && !disconnected && named(current) {
            return None;
        }
        let preferred = self.prefs.order.iter().find(|id| added(id));
        let next = preferred
            .cloned()
            .or_else(|| {
                (!first && !disconnected && !named(current))
                    .then(|| {
                        self.list
                            .iter()
                            .find(|d| {
                                added(&d.id)
                                    && !d.direct
                                    && (d.id.starts_with("wasapi:shared:")
                                        || d.id.starts_with("pw:node:bluez_")
                                        || d.id.starts_with("pw:node:alsa_output.usb"))
                            })
                            .map(|d| d.id.clone())
                    })
                    .flatten()
            })
            .or_else(|| disconnected.then(playback::default_device));
        next.filter(|id| id != current).map(|id| (id, disconnected))
    }
}

pub fn watch(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut before_cast = None;
        loop {
            let devices = playback::devices();
            let state = app.state::<AppState>();
            let mut desktop = state
                .desktop
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let active = state.cast_system.active();
            let previous = if active {
                before_cast.get_or_insert_with(|| desktop.list.clone());
                None
            } else {
                before_cast.take()
            };
            if desktop.list != devices || previous.is_some() {
                if active {
                    desktop.list = devices;
                } else {
                    if let Some(previous) = previous {
                        desktop.list = previous;
                    }
                    let mut player = state.playback();
                    if let Some((id, disconnected)) = desktop.update(devices, player.output()) {
                        if disconnected {
                            player.send(tonearm_engine::Command::Pause);
                        }
                        switch(&app, &mut player, &desktop, &id);
                    }
                }
                state.scenes.inventory();
                let _ = app.emit("desktop-outputs", ());
            }
            drop(desktop);
            std::thread::sleep(Duration::from_millis(1000));
        }
    });
}
pub fn switch(
    app: &tauri::AppHandle,
    player: &mut playback::Playback,
    desktop: &DesktopAudio,
    id: &str,
) {
    tauri::Manager::state::<crate::AppState>(app)
        .server
        .trace()
        .record(tonearm_core::diagnostics::Metric::Route, 0);
    player.set_desktop_output(id, desktop.limit(id));
    let _ = app.emit("player", playback::PlayerEvent::Output { id: id.into() });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn port(id: &str) -> OutputDevice {
        OutputDevice {
            id: id.into(),
            name: id.into(),
            direct: id.starts_with("hw:"),
        }
    }
    #[test]
    fn a_profile_keeps_lower_rates_exact_and_limits_a_higher_rate() {
        use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
        use tonearm_engine::process::choose_format;
        let memory = tonearm_engine::MemoryOutput::new();
        let mut output = RateLimit {
            output: Box::new(memory.clone()),
            limit: 96_000,
        };
        let native = AudioFormat {
            sample_rate: 44_100,
            bit_depth: 24,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        };
        let mut session = output
            .open(OutputRequest {
                format: native,
                exclusive: true,
            })
            .unwrap();
        let original = [0, 1, -1, 8_388_607, -8_388_608, 42];
        session
            .write(tonearm_engine::Samples::Int(&original))
            .unwrap();
        assert_eq!(session.accepted_format(), native);
        assert_eq!(memory.log().int, original);
        let high = AudioFormat {
            sample_rate: 384_000,
            ..native
        };
        assert!(
            output
                .open(OutputRequest {
                    format: high,
                    exclusive: true
                })
                .is_err()
        );
        assert_eq!(
            choose_format(high, &output.capabilities(2).unwrap()).unwrap(),
            AudioFormat {
                sample_rate: 96_000,
                ..native
            }
        );
    }
    #[test]
    fn reconnect_restores_device_and_rate_and_silent_is_sticky() {
        let dir = tempfile::tempdir().unwrap();
        let mut audio = DesktopAudio::load(dir.path(), "default");
        let dac = "hw:CARD=DUSK,DEV=0";
        audio.update(vec![port("default"), port(dac)], "default");
        audio.configure(dac, None).unwrap();
        audio.configure(dac, Some(192_000)).unwrap();
        assert_eq!(
            audio.update(vec![port("default")], dac),
            Some((playback::default_device(), true))
        );
        assert_eq!(
            audio.update(vec![port("default"), port(dac)], "default"),
            Some((dac.into(), false))
        );
        let mut again = DesktopAudio::load(dir.path(), "default");
        assert_eq!(again.limit(dac), 192_000);
        assert!(again.update(vec![port(dac)], SILENT).is_none());
    }
}

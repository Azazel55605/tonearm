//! Govee LAN lighting. The playback clock supplies observations, never UDP
//! calls. A single worker owns port 4002 for discovery and state capture.
mod effect;
pub mod meter;
mod protocol;
mod worker;
pub use protocol::Found;

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use utoipa::ToSchema;
use worker::{Message, Worker};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Off,
    Ambient,
    Reactive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Light {
    #[schema(value_type = String)]
    pub address: Ipv4Addr,
    pub name: String,
    /// Stable host-specific output handle, never an address to send commands to.
    pub target: String,
    pub mode: Mode,
    pub brightness: u8,
    pub smoothing: u8,
    pub delay_ms: u16,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Activity {
    pub state: &'static str,
    pub error: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub lights: Vec<Light>,
    pub activity: BTreeMap<String, Activity>,
    pub error: Option<String>,
}

pub use tonearm_core::glow::GlowReading as Levels;
#[derive(Debug, Clone)]
pub struct Frame {
    pub track: i64,
    pub position_ms: u64,
    pub color: Option<String>,
    /// None means no PCM is available. Preserve ambient colour.
    pub levels: Option<Levels>,
}

pub type Frames = BTreeMap<String, Frame>;
type Shared = Arc<Mutex<Status>>;

fn validate(lights: &[Light]) -> Result<(), String> {
    if lights.len() > 32 {
        return Err("Use up to 32 lights on this host.".into());
    }
    let mut ids = HashSet::new();
    for l in lights {
        if !protocol::private(l.address) {
            return Err("Enter a private IPv4 address on your LAN.".into());
        }
        if !ids.insert(l.address) {
            return Err("This light is already assigned.".into());
        }
        if l.name.trim().is_empty()
            || l.name.len() > 128
            || l.name.chars().any(char::is_control)
            || l.target.trim().is_empty()
            || l.target.len() > 512
            || l.target.chars().any(char::is_control)
        {
            return Err("Choose a light name and playback device.".into());
        }
        if !(1..=100).contains(&l.brightness) || l.smoothing > 100 || l.delay_ms > 3000 {
            return Err("Use 1–100% brightness, 0–100% smoothing and 0–3000 ms delay.".into());
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct Hub {
    path: PathBuf,
    status: Shared,
    worker: Mutex<Option<Worker>>,
    closed: AtomicBool,
}

impl Hub {
    pub fn new(dir: &Path) -> Self {
        let path = dir.join("lighting.json");
        let (lights, error) = match std::fs::read(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Vec::new(), None),
            Ok(bytes) => match serde_json::from_slice::<Vec<Light>>(&bytes) {
                Ok(lights) if validate(&lights).is_ok() => (lights, None),
                _ => (
                    Vec::new(),
                    Some(
                        "Couldn't read saved lights. Save to replace the damaged settings.".into(),
                    ),
                ),
            },
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        Self {
            path,
            status: Arc::new(Mutex::new(Status {
                lights,
                error,
                activity: BTreeMap::new(),
            })),
            worker: Mutex::default(),
            closed: AtomicBool::new(false),
        }
    }

    pub fn status(&self) -> Status {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// # Errors
    /// Invalid or duplicate entries and storage failures leave the active setup intact.
    pub fn save(&self, lights: Vec<Light>) -> Result<Status, String> {
        self.save_with(lights, |_| Ok(()))
    }

    /// Keep a temporary effect live while saving the corresponding user defaults.
    ///
    /// # Errors
    /// Invalid settings, failed edits or storage failures leave both versions intact.
    pub fn save_with(
        &self,
        lights: Vec<Light>,
        defaults: impl FnOnce(&mut [Light]) -> Result<(), String>,
    ) -> Result<Status, String> {
        validate(&lights)?;
        let mut handle = self.worker.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = self.path.parent().ok_or("Missing config directory.")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        let mut saved = lights.clone();
        defaults(&mut saved)?;
        validate(&saved)?;
        serde_json::to_writer(&mut tmp, &saved).map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        tmp.persist(&self.path).map_err(|e| e.to_string())?;
        let mut state = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        state.lights = lights;
        state.error = None;
        if let Some(worker) = handle.as_mut() {
            worker.wake();
        }
        Ok(state.clone())
    }

    /// Change the running effect without storing the scene as the user's new default.
    /// Keep discovery, addresses and assignments under the regular configuration path.
    pub fn adjust_session(&self, change: impl FnOnce(&mut [Light])) {
        let mut worker = self.worker.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        let mut edits = state.lights.clone();
        change(&mut edits);
        for (light, edit) in state.lights.iter_mut().zip(edits) {
            light.mode = edit.mode;
            light.brightness = edit.brightness.clamp(1, 100);
        }
        if let Some(worker) = worker.as_mut() {
            worker.wake();
        }
    }

    /// A target only needs a PCM analyser while a reactive light follows it.
    pub fn targets(&self) -> BTreeMap<String, bool> {
        let mut result = BTreeMap::new();
        for l in &self
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lights
        {
            if l.mode != Mode::Off {
                *result.entry(l.target.clone()).or_default() |= l.mode == Mode::Reactive;
            }
        }
        result
    }

    fn send(&self, msg: Message) -> Result<(), String> {
        let mut handle = self.worker.lock().unwrap_or_else(PoisonError::into_inner);
        if self.closed.load(Ordering::Relaxed) {
            return Err("Lighting has stopped.".into());
        }
        if handle.is_none() {
            if matches!(&msg,Message::Frames(frames) if frames.is_empty()) {
                return Ok(());
            }
            *handle = Some(Worker::start(self.status.clone()).map_err(|e| e.to_string())?);
        }
        handle.as_ref().ok_or("Lighting unavailable.")?.send(msg)
    }

    /// Replace all playing targets. Empty input releases all previously active lights.
    pub fn publish(&self, frames: Frames) {
        if let Err(e) = self.send(Message::Frames(frames)) {
            self.status
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .error = Some(e);
        }
    }

    /// # Errors
    /// Reports an unavailable UDP port or a concurrent scan. Call off the UI thread.
    pub fn discover(&self) -> Result<Vec<Found>, String> {
        let (tx, rx) = mpsc::channel();
        self.send(Message::Scan(tx))?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| "The lighting scan timed out.")?
    }

    /// Finish restoration before the host exits.
    pub fn shutdown(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

#[cfg(test)]
mod tests;

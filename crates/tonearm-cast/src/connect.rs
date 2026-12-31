//! Wire protocol for native players. No file paths, stream URLs or credentials
//! are accepted as playback requests. The player resolves IDs in its own library.
use crate::{Control, Repeat, Snapshot};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const MAX_QUEUE: usize = 10_000;

/// Group targets are disjoint from the 43-character native player IDs.
pub fn is_sendspin(id: &str) -> bool {
    id.len() == 48 && id.starts_with("spin-")
}

/// Browser tabs fit the existing 43-character Connect wire format. A native
/// ID is an unpadded base64url 32-byte digest and can never end with '-'.
pub fn is_browser(id: &str) -> bool {
    id.len() == 43 && id.starts_with("web-") && id.ends_with('-')
}

pub fn has_remote_volume(id: &str) -> bool {
    is_sendspin(id) || is_browser(id)
}

/// Random per-process incarnation, distinct from the server's stable player ID.
/// # Errors
/// Returns an error if OS randomness is unavailable.
pub fn incarnation() -> crate::Result<String> {
    Ok(format!(
        "{:016x}",
        getrandom::u64().map_err(|e| e.to_string())?
    ))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct Sound {
    pub preset: Option<String>,
    pub bypass: bool,
    pub crossfeed: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    /// Can estimate the server clock and schedule a prepared playhead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timed_play: bool,
    /// Can validate and run a synced local listening scene.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scenes: bool,
    pub outputs: Vec<Choice>,
    pub output: String,
    pub presets: Vec<Choice>,
    pub sound: Sound,
    pub signal_path: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<tonearm_core::radio::Continuation>,
    pub ids: Vec<i64>,
    pub index: usize,
    pub position_ms: u64,
    pub shuffle: bool,
    pub repeat: Repeat,
}
impl Queue {
    pub fn from_snapshot(s: &Snapshot) -> Self {
        Self {
            continuation: s.continuation.clone(),
            ids: s.queue.clone(),
            index: s.index,
            position_ms: s.position_ms,
            shuffle: s.shuffle,
            repeat: s.repeat,
        }
    }
    pub fn valid(&self) -> bool {
        self.continuation
            .as_ref()
            .is_none_or(tonearm_core::radio::Continuation::server_valid)
            && valid_tracks(&self.ids)
            && self.index < self.ids.len()
            && u32::try_from(self.position_ms).is_ok()
    }
}

pub fn valid_tracks(ids: &[i64]) -> bool {
    !ids.is_empty() && ids.len() <= MAX_QUEUE && ids.iter().all(|&id| id > 0)
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    /// A handoff asks for a fresh playhead before starting the destination.
    Observe,
    /// The player compares this with its own synced definition before activation.
    Scene {
        definition: String,
    },
    /// Attach only after the old output acknowledged its pause.
    AdoptRadio {
        continuation: tonearm_core::radio::Continuation,
    },
    /// At this server time the current track should be playing at positionMs.
    #[serde(rename_all = "camelCase")]
    Align {
        at_ms: i64,
        position_ms: u64,
    },
    Transport {
        control: Control,
    },
    Transfer {
        queue: Queue,
        play: bool,
        output: Option<String>,
    },
    Output {
        id: String,
    },
    Sound {
        output: String,
        sound: Sound,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub revision: Option<u64>,
    pub session_id: Option<String>,
    pub action: Action,
}
impl Request {
    pub fn transport(control: Control) -> Self {
        Self {
            revision: control.revision,
            session_id: control.session_id.clone(),
            action: Action::Transport { control },
        }
    }
    pub fn matches(&self, s: &Snapshot) -> bool {
        self.session_id.as_ref().is_none_or(|v| v == &s.session_id)
            && self.revision.is_none_or(|v| v == s.revision)
    }
    /// Sendspin groups and browser tabs expose a fader. Native Connect players
    /// retain their own output volume policy.
    pub fn valid_for(&self, id: &str) -> bool {
        use crate::Command;
        if let Action::Transport { control } = &self.action
            && has_remote_volume(id)
            && matches!(
                control.command,
                Command::Volume { level: 0..=100 }
                    | Command::AdjustVolume { .. }
                    | Command::Mute { .. }
            )
        {
            return true;
        }
        self.valid()
    }
    pub fn valid(&self) -> bool {
        use crate::Command;
        match &self.action {
            Action::Scene { definition } => {
                self.session_id.is_some() && self.revision.is_some() && definition.len() <= 65536
            }
            Action::AdoptRadio { continuation } => {
                self.session_id.is_some() && self.revision.is_some() && continuation.server_valid()
            }
            Action::Align { at_ms, position_ms } => {
                *at_ms > 0
                    && u32::try_from(*position_ms).is_ok()
                    && self.session_id.is_some()
                    && self.revision.is_some()
            }
            Action::Transport { control } => match &control.command {
                Command::Radio { station } => {
                    station.valid() && !control.command.has_device_tracks()
                }
                Command::ContinueRadio { discovery } => *discovery <= 100,
                Command::Load { ids, index } => valid_tracks(ids) && *index < ids.len(),
                Command::Insert { ids, .. } => valid_tracks(ids),
                Command::Seek { position_ms } => u32::try_from(*position_ms).is_ok(),
                Command::Volume { .. } | Command::AdjustVolume { .. } | Command::Mute { .. } => {
                    false
                }
                _ => true,
            },
            Action::Transfer { queue, .. } => queue.valid(),
            _ => true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Job {
    pub id: u64,
    pub guest: bool,
    /// Internal follower command. Only the leader records plays and resume.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirror: bool,
    pub request: Request,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Ack {
    pub id: u64,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub name: String,
    pub shared: bool,
    pub snapshot: Option<Snapshot>,
    pub position_ms: u64,
    pub ack: Option<Ack>,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct Poll {
    pub refresh: bool,
    pub job: Option<Job>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub player: String,
    pub output: String,
    pub ids: Vec<i64>,
    pub name: String,
    pub at_ms: i64,
    pub daily: bool,
}

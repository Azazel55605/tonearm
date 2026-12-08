//! The engine's player, the chosen output device, and events for the UI.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use serde::{Deserialize, Serialize};
use tonearm_core::signal_path::SignalPath;
use tonearm_engine::{
    AudioOutput, Command, Event, NullOutput, PlaybackState, Player, TrackSource, TrackSpec,
};

/// The silent output's id. Always available.
pub const SILENT: &str = "silent";

/// An output device the user can choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    /// True when the device is used directly, bypassing the system mixer.
    pub direct: bool,
}

/// Lists outputs: hardware first, then shared system devices, then silent.
pub fn devices() -> Vec<OutputDevice> {
    let mut out = Vec::new();
    #[cfg(target_os = "linux")]
    out.extend(
        tonearm_engine::alsa::devices()
            .into_iter()
            // Keep the list to what people pick: hardware, the default and PipeWire.
            .filter(|d| d.direct || matches!(d.id.as_str(), "default" | "pipewire" | "pulse"))
            .map(|d| OutputDevice {
                id: d.id,
                name: d.name,
                direct: d.direct,
            }),
    );
    out.push(OutputDevice {
        id: SILENT.into(),
        name: "Silent output (plays without sound)".into(),
        direct: false,
    });
    out
}

/// The output to use when nothing was chosen: the system default, which
/// shares the device with other apps.
pub fn default_device() -> String {
    if cfg!(target_os = "linux") {
        "default".into()
    } else {
        SILENT.into()
    }
}

fn open_output(id: &str) -> Box<dyn AudioOutput> {
    #[cfg(target_os = "linux")]
    if id != SILENT {
        return Box::new(tonearm_engine::alsa::AlsaOutput::new(id));
    }
    let _ = id;
    Box::new(NullOutput)
}

/// What the UI sends to start playback: server track ids with CUE offsets.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueTrack {
    pub id: i64,
    pub file_name: String,
    #[serde(default)]
    pub start_ms: u64,
    pub end_ms: Option<u64>,
}

/// Player events as the UI receives them on the `player` channel.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlayerEvent {
    State {
        state: &'static str,
    },
    Track {
        index: usize,
        id: String,
    },
    Position {
        ms: u64,
    },
    SignalPath {
        path: SignalPath,
    },
    Error {
        index: Option<usize>,
        message: String,
    },
    QueueEnded,
    Output {
        id: String,
    },
}

impl From<Event> for PlayerEvent {
    fn from(e: Event) -> Self {
        match e {
            Event::State(s) => Self::State {
                state: match s {
                    PlaybackState::Stopped => "stopped",
                    PlaybackState::Playing => "playing",
                    PlaybackState::Paused => "paused",
                },
            },
            Event::Track { index, id } => Self::Track { index, id },
            Event::Position { ms } => Self::Position { ms },
            Event::SignalPath(path) => Self::SignalPath { path },
            Event::Error { index, message } => Self::Error { index, message },
            Event::QueueEnded => Self::QueueEnded,
        }
    }
}

/// Owns the player. Changing the output replaces it.
pub struct Playback {
    player: Player,
    output: String,
}

impl std::fmt::Debug for Playback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Playback")
            .field("output", &self.output)
            .finish_non_exhaustive()
    }
}

impl Playback {
    /// Starts a player on `output`; `forward` receives every event.
    pub fn start(output: &str, forward: impl Fn(PlayerEvent) + Send + 'static) -> Self {
        let (player, events) = Player::spawn(open_output(output));
        spawn_forwarder(events, forward);
        Self {
            player,
            output: output.to_owned(),
        }
    }

    pub fn output(&self) -> &str {
        &self.output
    }

    pub fn send(&self, c: Command) {
        self.player.send(c);
    }

    /// Replaces the queue with server tracks.
    pub fn load(
        &self,
        queue: Vec<(QueueTrack, Arc<dyn tonearm_engine::StreamOpener>)>,
        start: usize,
    ) {
        let specs = queue
            .into_iter()
            .map(|(t, opener)| TrackSpec {
                id: t.id.to_string(),
                source: TrackSource::Stream(opener),
                start_ms: t.start_ms,
                end_ms: t.end_ms,
            })
            .collect();
        self.player.send(Command::Load {
            queue: specs,
            start,
            play: true,
        });
    }
}

fn spawn_forwarder(events: Receiver<Event>, forward: impl Fn(PlayerEvent) + Send + 'static) {
    std::thread::Builder::new()
        .name("tonearm-events".into())
        .spawn(move || {
            // Ends when the player (and so its sender) is dropped.
            for e in events {
                forward(e.into());
            }
        })
        .expect("start the event thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_output_is_always_offered() {
        assert!(devices().iter().any(|d| d.id == SILENT));
    }

    #[test]
    fn events_serialise_with_a_type_tag() {
        let json = serde_json::to_value(PlayerEvent::from(Event::Position { ms: 1500 })).unwrap();
        assert_eq!(json, serde_json::json!({"type": "position", "ms": 1500}));
        let json = serde_json::to_value(PlayerEvent::from(Event::QueueEnded)).unwrap();
        assert_eq!(json, serde_json::json!({"type": "queueEnded"}));
    }
}

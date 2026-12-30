//! A portable listening scene is a patch. Endpoint identities, addresses and
//! permission to run it automatically belong to the installation.
use crate::{
    ambient::Mix,
    loudness::Normalization,
    sound::{Crossfade, Crossfeed},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    #[default]
    Current,
    Local,
    Output,
    Receiver,
    Player,
    Room,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Transport {
    Play,
    Pause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LightMode {
    Off,
    Ambient,
    Reactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lighting {
    pub mode: LightMode,
    pub brightness: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum Ambient {
    Off,
    Overlay { mix: Box<Mix>, level: u8 },
    Source { mix: Box<Mix> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum Timer {
    Off,
    Track,
    Album,
    Minutes { minutes: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scene {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub target: Target,
    pub volume: Option<u8>,
    pub ceiling: Option<u8>,
    /// Built-in or user preset ID. "off" disables the EQ.
    pub eq: Option<String>,
    pub crossfeed: Option<Crossfeed>,
    pub normalization: Option<Normalization>,
    pub crossfade: Option<Crossfade>,
    pub lighting: Option<Lighting>,
    pub ambient: Option<Ambient>,
    pub timer: Option<Timer>,
    pub transport: Option<Transport>,
}

impl Scene {
    /// # Errors
    /// Invalid or conflicting settings must never be silently clamped during sync.
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || self.id.len() > 64
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("Choose a valid scene ID.".into());
        }
        if self.name.trim().is_empty()
            || self.name.chars().count() > 64
            || self.name.chars().any(char::is_control)
        {
            return Err("Choose a scene name of 1 to 64 characters.".into());
        }
        if self.volume.is_some_and(|v| v > 100)
            || self.ceiling.is_some_and(|v| v > 100)
            || self.volume.zip(self.ceiling).is_some_and(|(v, c)| v > c)
        {
            return Err(
                "Choose 0–100% and keep the starting volume at or below the ceiling.".into(),
            );
        }
        if self.eq.as_ref().is_some_and(|s| {
            s.trim().is_empty() || s.len() > 128 || s.chars().any(char::is_control)
        }) {
            return Err("Choose an EQ preset or turn EQ off.".into());
        }
        if self.normalization.is_some_and(|n| n != n.clamped()) {
            return Err("Choose a supported loudness target.".into());
        }
        if self
            .crossfade
            .is_some_and(|f| !(1..=15).contains(&f.seconds))
        {
            return Err("Choose a fade between 1 and 15 seconds.".into());
        }
        if self
            .lighting
            .and_then(|l| l.brightness)
            .is_some_and(|b| !(1..=100).contains(&b))
        {
            return Err("Choose 1–100% brightness.".into());
        }
        if matches!(self.timer, Some(Timer::Minutes {minutes}) if ![15,30,45,60].contains(&minutes))
        {
            return Err("Choose a timer of 15, 30, 45 or 60 minutes.".into());
        }
        match &self.ambient {
            Some(Ambient::Overlay { mix, level }) => {
                if *level > 100 {
                    return Err("Choose 0–100% for the ambient level.".into());
                }
                mix.validate()?;
            }
            Some(Ambient::Source { mix }) => {
                if self.transport == Some(Transport::Pause) {
                    return Err("A scene cannot start a soundscape and pause it.".into());
                }
                mix.validate()?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// One revision for the ordered collection, including deletions. The client
/// can work offline without turning a missed deletion into a new scene.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub revision: i64,
    pub scenes: Vec<Scene>,
}

impl Catalog {
    /// # Errors
    /// Enforce identical limits for device-only and server libraries.
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 || self.scenes.len() > 64 {
            return Err("Keep up to 64 scenes in this library.".into());
        }
        let mut ids = BTreeSet::new();
        for scene in &self.scenes {
            scene.validate()?;
            if !ids.insert(&scene.id) {
                return Err("Each scene needs its own ID.".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn zero_is_a_level_and_physical_settings_never_sync() {
        let s: Scene =
            serde_json::from_value(json!({"id":"desk","name":"Desk","volume":0,"ceiling":0}))
                .unwrap();
        s.validate().unwrap();
        assert_eq!(s.volume, Some(0));
        assert_eq!(s.timer, None);
        for extra in ["address", "outputId", "schedule", "onConnect", "mapping"] {
            let mut v = serde_json::to_value(&s).unwrap();
            v[extra] = json!("private");
            assert!(serde_json::from_value::<Scene>(v).is_err());
        }
        let mut bad = s.clone();
        bad.volume = Some(1);
        assert!(bad.validate().is_err());
        assert!(
            Catalog {
                revision: 0,
                scenes: vec![s.clone(), s]
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn validate_both_soundscape_paths() {
        for mode in ["overlay", "source"] {
            let mut ambient = json!({"mode":mode,"mix":{"rain":42}});
            if mode == "overlay" {
                ambient["level"] = json!(12);
            }
            let mut scene: Scene =
                serde_json::from_value(json!({"id":"rain","name":"Rain","ambient":ambient}))
                    .unwrap();
            scene.validate().unwrap();
            scene.timer = Some(Timer::Minutes { minutes: 0 });
            assert!(scene.validate().is_err());
        }
    }
}

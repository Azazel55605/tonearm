//! Only portable definitions cross the network. A shortcut or automatic
//! activation is permission for the reviewed version on this installation.
use super::{AppState, Scene, Target};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use tonearm_cast::connect::incarnation;
use tonearm_core::scenes::Catalog;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Endpoint {
    Output { key: String },
    Receiver { id: i64, uid: String },
    Player { id: String },
    Room { id: String },
}

impl Endpoint {
    pub fn target(&self) -> Target {
        match self {
            Self::Output { .. } => Target::Output,
            Self::Receiver { .. } => Target::Receiver,
            Self::Player { .. } => Target::Player,
            Self::Room { .. } => Target::Room,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Schedule {
    Once {
        #[serde(rename = "atMs")]
        at_ms: i64,
    },
    Weekly {
        days: Vec<u8>,
        minute: u16,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Setup {
    pub endpoint: Option<Endpoint>,
    pub schedule: Option<Schedule>,
    pub on_connect: Option<String>,
    pub shortcut: bool,
}

impl Setup {
    // Removing automation must remain possible when a DAC is unplugged.
    // New permissions and changed device identities still need a live check.
    pub fn needs_output_check(&self, previous: Option<&Self>) -> bool {
        matches!(self.endpoint, Some(Endpoint::Output { .. }))
            && previous.is_none_or(|old| {
                self.endpoint != old.endpoint
                    || (self.on_connect.is_some() && self.on_connect != old.on_connect)
                    || (self.schedule.is_some() && self.schedule != old.schedule)
                    || (self.shortcut && !old.shortcut)
            })
    }

    pub fn validate(&self, scene: &Scene) -> Result<(), String> {
        if self
            .endpoint
            .as_ref()
            .is_some_and(|e| e.target() != scene.target)
        {
            return Err("Choose a destination of the same type as this scene.".into());
        }
        let valid = |id: &str| {
            !id.trim().is_empty() && id.len() <= 1024 && !id.chars().any(char::is_control)
        };
        match &self.endpoint {
            Some(Endpoint::Output { key }) if !valid(key) => return Err("Choose an output.".into()),
            Some(Endpoint::Receiver { id, uid }) if *id <= 0 || !valid(uid) => {
                return Err("Choose a receiver.".into());
            }
            Some(Endpoint::Player { id } | Endpoint::Room { id }) if !valid(id) => {
                return Err("Choose a room or player.".into());
            }
            _ => {}
        }
        if self.on_connect.is_some()
            && (scene.transport == Some(tonearm_core::scenes::Transport::Play)
                || matches!(
                    scene.ambient,
                    Some(tonearm_core::scenes::Ambient::Source { .. })
                ))
        {
            return Err(
                "Device triggers cannot start audio. Use headphone resume for interrupted music."
                    .into(),
            );
        }
        if let Some(trigger) = &self.on_connect
            && !matches!(&self.endpoint,Some(Endpoint::Output{key}) if key==trigger)
        {
            return Err("Map the scene to the device that triggers it.".into());
        }
        if self.endpoint.is_none()
            && !matches!(scene.target, Target::Current | Target::Local)
            && (self.schedule.is_some() || self.shortcut)
        {
            return Err("Map the destination on this device first.".into());
        }
        match &self.schedule {
            Some(Schedule::Once { at_ms }) if *at_ms <= chrono::Utc::now().timestamp_millis() => {
                Err("Choose a time in the future.".into())
            }
            Some(Schedule::Weekly { days, minute })
                if days.is_empty()
                    || days.len() > 7
                    || *minute >= 1440
                    || days.iter().any(|d| !(1..=7).contains(d)) =>
            {
                Err("Choose weekdays from 1 to 7 and a minute from 0 to 1439.".into())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub setup: Setup,
    pub token: Option<String>,
    pub last_day: Option<i32>,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Library {
    pub version: u64,
    pub catalog: Catalog,
    pub pending: bool,
    pub conflict: Option<Catalog>,
    pub bindings: BTreeMap<String, Binding>,
    pub last_run: Option<serde_json::Value>,
}

impl Library {
    pub fn find(&self, id: &str) -> Result<&Scene, String> {
        self.catalog
            .scenes
            .iter()
            .find(|row| row.id == id)
            .ok_or_else(|| "This scene no longer exists.".into())
    }

    pub fn check(&self, version: u64) -> Result<(), String> {
        if version != self.version {
            return Err("Scenes changed. Refresh and try again.".into());
        }
        Ok(())
    }

    fn replace(&mut self, catalog: Catalog) {
        self.bindings.retain(|id, b| {
            let Some(new) = catalog.scenes.iter().find(|s| s.id == *id) else {
                return false;
            };
            if self.catalog.scenes.iter().find(|s| s.id == *id) != Some(new) {
                // Editing on a different device must not arm a new action here.
                if b.setup
                    .endpoint
                    .as_ref()
                    .is_some_and(|e| e.target() != new.target)
                {
                    return false;
                }
                b.setup.schedule = None;
                b.setup.on_connect = None;
                b.setup.shortcut = false;
                b.token = None;
                b.last_day = None;
            }
            true
        });
        self.catalog = catalog;
        self.version += 1;
    }

    pub fn edit(&mut self, version: u64, scenes: Vec<Scene>, synced: bool) -> Result<(), String> {
        self.check(version)?;
        if self.conflict.is_some() {
            return Err("Resolve the scene changes from the other player first.".into());
        }
        let catalog = Catalog {
            revision: self.catalog.revision,
            scenes,
        };
        catalog.validate()?;
        if catalog != self.catalog {
            self.replace(catalog);
            self.pending = synced;
        }
        Ok(())
    }

    pub fn configure(&mut self, id: &str, version: u64, setup: Setup) -> Result<(), String> {
        self.check(version)?;
        setup.validate(self.find(id)?)?;
        if let Some(key) = &setup.on_connect
            && self
                .bindings
                .iter()
                .any(|(i, b)| i != id && b.setup.on_connect.as_ref() == Some(key))
        {
            return Err("This output already triggers another scene.".into());
        }
        if setup.shortcut
            && self
                .bindings
                .iter()
                .filter(|(i, b)| i.as_str() != id && b.setup.shortcut)
                .count()
                >= 3
        {
            return Err("Choose up to three shortcut scenes.".into());
        }
        let old = self.bindings.get(id);
        let token = if setup.shortcut {
            Some(
                match old
                    .filter(|b| b.setup.endpoint == setup.endpoint)
                    .and_then(|b| b.token.clone())
                {
                    Some(t) => t,
                    None => format!("{}{}", incarnation()?, incarnation()?),
                },
            )
        } else {
            None
        };
        let last_day = old
            .filter(|b| b.setup.schedule == setup.schedule)
            .and_then(|b| b.last_day);
        self.bindings.insert(
            id.into(),
            Binding {
                setup,
                token,
                last_day,
            },
        );
        self.version += 1;
        Ok(())
    }

    pub fn resolve(&mut self, version: u64, use_server: bool) -> Result<(), String> {
        self.check(version)?;
        let other = self
            .conflict
            .take()
            .ok_or("There are no conflicting scenes.")?;
        if use_server {
            self.replace(other);
            self.pending = false;
        } else {
            self.catalog.revision = other.revision;
            self.pending = true;
            self.version += 1;
        }
        Ok(())
    }

    fn merge(&mut self, server: Catalog) {
        if self.catalog.scenes == server.scenes {
            self.catalog.revision = server.revision;
            self.pending = false;
            self.conflict = None;
        } else if self.pending {
            if self.conflict.as_ref() != Some(&server) {
                self.conflict = Some(server);
                self.version += 1;
            }
        } else {
            self.replace(server);
        }
    }
}

fn fingerprint(id: &str) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(id.as_bytes()) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub fn account(s: &AppState) -> String {
    s.server
        .history_connection()
        .map_or_else(|| "device".into(), |(id, _)| fingerprint(&id))
}

pub fn update<T>(
    s: &AppState,
    owner: &str,
    edit: impl FnOnce(&mut Library) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = s
        .scenes
        .disk
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if owner != account(s) {
        return Err("The active account changed.".into());
    }
    let path = s.config_dir.join(format!("scenes-{owner}.json"));
    let old: Library = match std::fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("Cannot read your scenes. {e}"))?
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Library::default(),
        Err(e) => return Err(e.to_string()),
    };
    let mut next = old.clone();
    let result = edit(&mut next)?;
    if next != old {
        crate::save_json(&path, &next)?;
    }
    Ok(result)
}

pub fn read(s: &AppState, owner: &str) -> Result<Library, String> {
    update(s, owner, |lib| Ok(lib.clone()))
}

/// The I/O lock is released while waiting for the server. An edit that
/// arrives during our PUT keeps the new local patch and the acknowledged base.
pub fn sync(s: &AppState, owner: &str) -> Result<bool, String> {
    let Some((id, client)) = s.server.history_connection() else {
        return Ok(false);
    };
    if fingerprint(&id) != owner {
        return Err("The active account changed.".into());
    }
    let local = read(s, owner)?;
    if client.offline() || local.conflict.is_some() {
        return Ok(false);
    }
    let fetch = || client.get_json("scenes").map_err(|e| e.to_string());
    let server = if local.pending {
        let data = serde_json::to_value(&local.catalog).map_err(|e| e.to_string())?;
        match client.send_json("PUT", "scenes", Some(&data)) {
            Ok(data) => data,
            Err(tonearm_client::ClientError::Server { status: 409, .. }) => fetch()?,
            Err(e) => return Err(e.to_string()),
        }
    } else {
        fetch()?
    };
    let catalog: Catalog = serde_json::from_value(server).map_err(|e| e.to_string())?;
    catalog.validate()?;
    update(s, owner, |lib| {
        let old = lib.clone();
        if lib.catalog == local.catalog {
            lib.merge(catalog);
        } else if local.pending && local.catalog.scenes == catalog.scenes {
            lib.catalog.revision = catalog.revision;
        }
        Ok(*lib != old)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn scene(volume: u8) -> Scene {
        serde_json::from_value(json!({"id":"desk","name":"Desk","volume":volume,"target":"output"}))
            .unwrap()
    }

    #[test]
    fn offline_edits_do_not_overwrite_a_newer_version_or_rearm_triggers() {
        let mut l = Library::default();
        l.edit(0, vec![scene(30)], true).unwrap();
        l.configure(
            "desk",
            1,
            Setup {
                endpoint: Some(Endpoint::Output {
                    key: "headset".into(),
                }),
                on_connect: Some("headset".into()),
                shortcut: true,
                ..Setup::default()
            },
        )
        .unwrap();
        let other = Catalog {
            revision: 1,
            scenes: vec![scene(45)],
        };
        l.merge(other.clone());
        assert_eq!(l.catalog.scenes[0].volume, Some(30));
        assert_eq!(l.conflict, Some(other));
        assert!(l.resolve(1, true).is_err());
        l.resolve(l.version, true).unwrap();
        let binding = &l.bindings["desk"];
        assert!(
            binding.setup.endpoint.is_some()
                && binding.setup.on_connect.is_none()
                && binding.token.is_none()
        );
        assert!(!l.pending);
        l.edit(l.version, vec![], true).unwrap();
        assert!(l.bindings.is_empty());
    }
    #[test]
    fn offline_output_allows_revocation_but_requires_presence_to_arm_or_remap() {
        let saved = Setup {
            endpoint: Some(Endpoint::Output {
                key: "phones".into(),
            }),
            on_connect: Some("phones".into()),
            shortcut: true,
            schedule: Some(Schedule::Weekly {
                days: vec![1],
                minute: 300,
            }),
        };
        let off = Setup {
            endpoint: saved.endpoint.clone(),
            ..Setup::default()
        };
        assert!(!off.needs_output_check(Some(&saved)));
        assert!(saved.needs_output_check(Some(&off)));
        assert!(off.needs_output_check(None));
        let other = Setup {
            endpoint: Some(Endpoint::Output {
                key: "other".into(),
            }),
            ..Setup::default()
        };
        assert!(other.needs_output_check(Some(&saved)));
        let later = Setup {
            schedule: Some(Schedule::Weekly {
                days: vec![5],
                minute: 300,
            }),
            ..saved.clone()
        };
        assert!(later.needs_output_check(Some(&saved)));
    }

    #[test]
    fn shortcut_grants_rotate_and_a_device_cannot_bypass_headphone_resume() {
        let mut l = Library::default();
        l.edit(0, vec![scene(22)], true).unwrap();
        let setup = |key: &str| Setup {
            endpoint: Some(Endpoint::Output { key: key.into() }),
            on_connect: Some(key.into()),
            shortcut: true,
            ..Setup::default()
        };
        l.configure("desk", 1, setup("phones")).unwrap();
        let old = l.bindings["desk"].token.clone();
        assert!(old.is_some());
        l.configure("desk", 2, setup("other")).unwrap();
        assert_ne!(old, l.bindings["desk"].token);
        let mut start = scene(22);
        start.transport = Some(tonearm_core::scenes::Transport::Play);
        assert!(setup("other").validate(&start).is_err());
        start.transport = None;
        start.ambient =
            Some(serde_json::from_value(json!({"mode":"source","mix":{"rain":20}})).unwrap());
        assert!(setup("other").validate(&start).is_err());
        l.edit(3, vec![start], true).unwrap();
        assert!(l.bindings["desk"].token.is_none());
        assert!(l.bindings["desk"].setup.on_connect.is_none());
    }
    #[test]
    fn retry_after_lost_ack_and_conflict_resolution_keep_local_intent() {
        let mut l = Library::default();
        l.edit(0, vec![scene(30)], true).unwrap();
        l.merge(Catalog {
            revision: 1,
            scenes: vec![scene(30)],
        });
        assert!(!l.pending && l.conflict.is_none());
        l.edit(l.version, vec![scene(15)], true).unwrap();
        l.merge(Catalog {
            revision: 2,
            scenes: vec![scene(60)],
        });
        l.resolve(l.version, false).unwrap();
        assert_eq!(l.catalog.revision, 2);
        assert!(l.pending && l.conflict.is_none());
        assert_eq!(l.catalog.scenes[0].volume, Some(15));
    }
}

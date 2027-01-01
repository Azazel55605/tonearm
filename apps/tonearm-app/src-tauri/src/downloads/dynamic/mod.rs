//! Automatic downloads use the same verified files and transfer queue as pins.
//! Their owners are reserved keys. A manual entry always wins ownership.
mod conditions;
mod planner;
mod refresh;
#[cfg(test)]
mod tests;

use super::{
    Catalog, Downloads, Entry, Item, Quality, State, Status, Track, allowed, wifi_available,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use tonearm_listening::discovery::Mode;

const PREVIOUS: &str = "dynamic:previous";
const SPACE_RESERVE: u64 = 64 * 1024 * 1024;

// Stable tie order when two sources want the same track.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
enum Source {
    Favourites,
    Frequent,
    Discovery,
    Recent,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Favourites => "favourites",
            Self::Frequent => "frequent",
            Self::Discovery => "discovery",
        }
    }

    fn key(self) -> String {
        format!("dynamic:{}", self.name())
    }

    fn title(self) -> &'static str {
        match self {
            Self::Recent => "Recently added",
            Self::Favourites => "Favourite tracks",
            Self::Frequent => "Frequently played",
            Self::Discovery => "Discovery",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Network {
    Any,
    Wifi,
    Unmetered,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    budget_bytes: u64,
    sources: BTreeMap<Source, Quality>,
    network: Network,
    charging_only: bool,
    #[serde(default)]
    discovery_mode: Mode,
}

impl Policy {
    fn validate(&self) -> Result<(), String> {
        if self.budget_bytes == 0 || self.budget_bytes > (1 << 53) - 1 {
            return Err("Choose a positive storage budget for dynamic downloads.".into());
        }
        if self.sources.is_empty() {
            return Err("Choose at least one source for dynamic downloads.".into());
        }
        Ok(())
    }

    fn blocked(&self, catalog: &Catalog) -> Option<&'static str> {
        if catalog.settings.offline_mode {
            Some("offline")
        } else if catalog.paused {
            Some("paused")
        } else if !allowed() {
            Some("background")
        } else if catalog.settings.wifi_only && !wifi_available() {
            Some("wifi")
        } else if self.network == Network::Any && !self.charging_only {
            None
        } else {
            conditions::current().blocked(self)
        }
    }
}

#[derive(Default, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rotation {
    pub(super) policy: Option<Policy>,
    pub(super) stamp: Option<String>,
    updated_at: Option<i64>,
    space_limited: bool,
}

impl Entry {
    pub(super) fn automatic(&self) -> bool {
        self.item.key.starts_with("dynamic:")
    }

    pub(super) fn current_file(
        &self,
        track: &Track,
        encoded: &BTreeMap<i64, Quality>,
        digests: &BTreeMap<i64, String>,
    ) -> bool {
        self.item.key == PREVIOUS
            || (track.matches_source(digests)
                && (!self.automatic()
                    || encoded.get(&track.id).copied().unwrap_or_default() == self.quality))
    }

    fn automatic_entry(key: String, title: &str, quality: Quality, tracks: Vec<Track>) -> Self {
        Self {
            item: Item {
                title: title.into(),
                kind: "mix".into(),
                seed: key.clone(),
                key,
                artwork_id: tracks.iter().find_map(Track::artwork_id),
                subtitle: "Dynamic downloads".into(),
            },
            quality,
            tracks,
            added_at: tonearm_listening::now_ms().unsigned_abs(),
            revision: None,
            state: Status::Waiting,
            error: None,
            cursor: 0,
        }
    }
}

impl Catalog {
    // Works offline and uses the original server metadata in the catalogue.
    // A playable MP3's file_size describes the rendition, not the source file.
    pub(super) fn pin_dynamic(&mut self, id: i64) -> Result<(), String> {
        let track = self
            .automatic_tracks()
            .find(|t| t.id == id)
            .cloned()
            .ok_or("This track is no longer in dynamic downloads.")?;
        let key = format!("track:{id}");
        let info = Item {
            key: key.clone(),
            kind: "track".into(),
            seed: key.clone(),
            title: track
                .metadata
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(&track.file_name)
                .to_owned(),
            subtitle: track
                .metadata
                .get("artist")
                .and_then(|a| a.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
            artwork_id: track.artwork_id(),
        };
        self.add(info, vec![track])?;
        if self.stored.contains_key(&id) {
            let quality = self.quality(id);
            if let Some(entry) = self.entries.iter_mut().find(|e| e.item.key == key) {
                entry.quality = quality;
            }
        }
        Ok(())
    }

    pub(super) fn configure_dynamic(&mut self, policy: Option<Policy>) -> Result<(), String> {
        if let Some(p) = &policy {
            p.validate()?;
            // Cancel pending transfers at the previous quality. Already saved
            // audio remains usable while the replacement plan is being built.
            for entry in self.entries.iter_mut().filter(|e| e.automatic()) {
                if p.sources.iter().any(|(source, quality)| {
                    source.key() == entry.item.key && *quality != entry.quality
                }) {
                    entry.tracks.retain(|t| self.stored.contains_key(&t.id));
                }
            }
        }
        self.dynamic = Rotation {
            policy,
            ..Rotation::default()
        };
        Ok(())
    }

    pub(super) fn remove_download(&mut self, key: &str) {
        self.entries.retain(|e| e.item.key != key);
        if let Some(policy) = &mut self.dynamic.policy {
            policy.sources.retain(|source, _| source.key() != key);
            if policy.sources.is_empty() {
                self.dynamic = Rotation::default();
            }
        }
        self.invalidate_dynamic();
    }

    pub(super) fn invalidate_dynamic(&mut self) {
        self.dynamic.stamp = None;
    }

    pub(super) fn blocked_dynamic(&self) -> Option<&'static str> {
        self.dynamic.policy.as_ref()?.blocked(self)
    }

    pub(super) fn can_transfer(&self, key: &str) -> bool {
        if self.paused || self.settings.offline_mode || !allowed() {
            return false;
        }
        if key.starts_with("dynamic:") {
            self.dynamic.policy.is_some() && self.blocked_dynamic().is_none()
        } else {
            !self.settings.wifi_only || wifi_available()
        }
    }

    fn pinned_bytes(&self) -> u64 {
        self.projection(None)
            .values()
            .copied()
            .fold(self.material_bytes(), u64::saturating_add)
    }

    fn capacity(&self, policy: &Policy) -> u64 {
        self.settings
            .limit_bytes
            .map_or(policy.budget_bytes, |max| {
                policy
                    .budget_bytes
                    .min(max.saturating_sub(self.pinned_bytes()))
            })
    }

    pub(super) fn automatic_tracks(&self) -> impl Iterator<Item = &Track> {
        self.entries
            .iter()
            .filter(|e| e.automatic())
            .flat_map(|e| &e.tracks)
    }

    pub(super) fn has_previous(&self) -> bool {
        self.entries.iter().any(|e| e.item.key == PREVIOUS)
    }

    fn saved_bytes(&self) -> u64 {
        self.automatic_tracks()
            .filter_map(|t| self.stored.get(&t.id))
            .copied()
            .sum()
    }

    // Always reserve the full manual queue, including paused and unfinished pins.
    // Reclaim automatic entries first on a smaller limit or a new pin.
    pub(super) fn trim_dynamic(&mut self) {
        let Some(policy) = &self.dynamic.policy else {
            self.entries.retain(|e| !e.automatic());
            return;
        };
        let mut budget = self.capacity(policy);
        let mut ids: BTreeSet<_> = self.projection(None).into_keys().collect();
        let mut actual = budget;
        let mut replacing = false;
        self.entries.retain_mut(|entry| {
            if !entry.automatic() {
                return true;
            }
            let previous = entry.item.key == PREVIOUS;
            if previous && !replacing
                || !previous && !policy.sources.keys().any(|s| s.key() == entry.item.key)
            {
                return false;
            }
            entry.tracks.retain(|t| {
                if !ids.insert(t.id) {
                    return false;
                }
                let saved = self.stored.get(&t.id).copied().unwrap_or_default();
                let ready = saved > 0
                    && (previous
                        || (t.matches_source(&self.digests)
                            && self.encoded.get(&t.id).copied().unwrap_or_default()
                                == entry.quality));
                let bytes = if ready {
                    saved
                } else {
                    t.projected(entry.quality)
                };
                if saved > actual || (previous && saved == 0) || (!previous && bytes > budget) {
                    return false;
                }
                actual -= saved;
                if !previous {
                    budget -= bytes;
                    replacing |= !ready;
                }
                true
            });
            entry.item.artwork_id = entry.tracks.iter().find_map(Track::artwork_id);
            !entry.tracks.is_empty()
        });
    }

    pub(super) fn automatic_size(&self, t: &Track, q: Quality) -> u64 {
        if self.quality(t.id) == q {
            self.bytes(t, q)
        } else {
            t.projected(q)
        }
    }

    pub(super) fn dynamic_fits(&self, id: i64, size: u64) -> bool {
        let Some(policy) = &self.dynamic.policy else {
            return false;
        };
        let used = self
            .entries
            .iter()
            .filter(|e| e.automatic() && e.item.key != PREVIOUS)
            .flat_map(|e| &e.tracks)
            .filter(|t| t.id != id)
            .filter_map(|t| self.stored.get(&t.id))
            .copied()
            .fold(size, u64::saturating_add);
        used <= self.capacity(policy)
    }
}

impl Downloads {
    pub(super) fn replace_dynamic(
        &self,
        state: &mut State,
        track: &Track,
        quality: Quality,
        len: u64,
    ) -> Result<(), String> {
        let id = track.id;
        let old = state
            .catalog
            .stored
            .contains_key(&id)
            .then(|| state.catalog.path(&self.dir, id));
        let mut next = state.catalog.clone();
        next.record_file(id, len, quality, track.digest());
        self.commit(state, next, false)?;
        if let Some(path) = old
            && path != state.catalog.path(&self.dir, id)
        {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }

    fn space(&self) -> Result<u64, String> {
        fs4::available_space(&self.dir).map_err(|e| format!("Cannot check free storage. {e}"))
    }

    pub(super) fn check_space(&self, bytes: u64) -> Result<(), String> {
        if self.space()? < bytes.saturating_add(SPACE_RESERVE) {
            return Err("Low storage. Free some space and retry dynamic downloads.".into());
        }
        Ok(())
    }

    pub(super) fn dynamic_state(&self, state: &State) -> Value {
        let catalog = &state.catalog;
        let rotation = &catalog.dynamic;
        let policy = rotation.policy.as_ref();
        let planned: u64 = catalog
            .entries
            .iter()
            .filter(|e| e.automatic() && e.item.key != PREVIOUS)
            .map(|e| {
                e.tracks
                    .iter()
                    .map(|t| catalog.automatic_size(t, e.quality))
                    .sum::<u64>()
            })
            .sum();
        json!({
            "policy": policy, "updatedAt": rotation.updated_at, "plannedBytes": planned,
            "storedBytes": catalog.saved_bytes(), "budgetBytes": policy.map_or(0, |p|catalog.capacity(p)),
            "freeBytes": self.space().ok(), "reserveBytes": SPACE_RESERVE,
            "blockedBy": catalog.blocked_dynamic(), "spaceLimited": rotation.space_limited,
            "refreshing": state.rotation.refreshing, "error": state.rotation.error,
        })
    }
}

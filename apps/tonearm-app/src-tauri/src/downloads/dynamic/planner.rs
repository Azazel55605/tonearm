//! Allocate by bytes, not track count. A source that runs out of candidates
//! gives its unused share to the other sources. Keep the ranking stable.
use super::{
    BTreeMap, BTreeSet, Catalog, Entry, PREVIOUS, Policy, Quality, SPACE_RESERVE, Source, Status,
    Track, Value, json,
};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Candidate {
    pub id: i64,
    pub file_size: u64,
    pub duration_ms: u64,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
}

impl Candidate {
    pub(super) fn projected(&self, quality: Quality, catalog: &Catalog) -> u64 {
        if quality == Quality::Original {
            return self.file_size;
        }
        if catalog.quality(self.id) == quality
            && let Some(&size) = catalog.stored.get(&self.id)
        {
            return size;
        }
        super::super::estimate(
            quality,
            self.duration_ms,
            self.start_ms,
            self.end_ms,
            self.file_size,
        )
    }
}

pub(super) type Rankings = BTreeMap<Source, Vec<Candidate>>;

struct Lane {
    source: Source,
    quality: Quality,
    spent: u64,
    candidates: std::vec::IntoIter<Candidate>,
    deferred: Vec<Candidate>,
}

pub(super) struct Selection {
    pub ids: BTreeMap<Source, Vec<i64>>,
    pub budget: u64,
    pub limited: bool,
    pub free: u64,
    pub unavailable: bool,
}

impl Catalog {
    pub(super) fn select(&self, policy: &Policy, free: u64, rankings: Rankings) -> Selection {
        let pins = self.projection(None);
        let mut used: BTreeSet<_> = pins.keys().copied().collect();
        let pending = pins
            .iter()
            .filter(|(id, _)| !self.stored.contains_key(id))
            .map(|(_, size)| *size)
            .fold(0, u64::saturating_add);
        let reserve = SPACE_RESERVE.saturating_add(pending);
        let staging = free.saturating_sub(reserve);
        let maximum = self.capacity(policy);
        let budget = maximum.min(staging.saturating_add(self.saved_bytes()));
        let mut left = budget;
        let mut ids = BTreeMap::<Source, Vec<i64>>::new();
        let mut unavailable =
            budget == 0 && maximum > 0 && rankings.values().any(|r| !r.is_empty());
        let mut lanes: Vec<_> = rankings
            .into_iter()
            .map(|(source, choices)| Lane {
                source,
                quality: policy.sources[&source],
                spent: 0,
                deferred: Vec::new(),
                candidates: choices.into_iter(),
            })
            .collect();

        // Reserve an equal share first so a single long recording cannot
        // crowd out another source. Then share the remainder, smallest total first.
        let share = budget / u64::try_from(lanes.len().max(1)).unwrap_or(1);
        for spill in [false, true] {
            while left > 0 {
                let Some(lane) = lanes
                    .iter_mut()
                    .filter(|l| l.candidates.len() > 0)
                    .min_by_key(|l| l.spent)
                else {
                    break;
                };
                let Some(t) = lane.candidates.next() else {
                    break;
                };
                if t.id <= 0
                    || tonearm_core::is_provider_id(t.id)
                    || t.file_size == 0
                    || used.contains(&t.id)
                {
                    continue;
                }
                let bytes = t.projected(lane.quality, self);
                if bytes > left {
                    continue;
                }
                if !spill && bytes > share - lane.spent {
                    lane.deferred.push(t);
                    continue;
                }
                if bytes > staging
                    && (!self.stored.contains_key(&t.id) || self.quality(t.id) != lane.quality)
                {
                    unavailable = true;
                    continue;
                }
                used.insert(t.id);
                ids.entry(lane.source).or_default().push(t.id);
                left -= bytes;
                lane.spent += bytes;
            }
            for lane in &mut lanes {
                lane.candidates = std::mem::take(&mut lane.deferred).into_iter();
            }
        }
        Selection {
            ids,
            budget,
            limited: maximum > budget || unavailable,
            free,
            unavailable,
        }
    }
}

pub(super) struct Plan {
    pub entries: Vec<Entry>,
    pub budget: u64,
    pub limited: bool,
    pub free: u64,
    pub unavailable: bool,
}

impl Selection {
    pub fn hydrate(
        self,
        c: &Catalog,
        policy: &Policy,
        mut tracks: BTreeMap<i64, Track>,
        force: bool,
    ) -> Result<Plan, String> {
        let mut entries = vec![];
        for (source, ids) in self.ids {
            let key = source.key();
            let tracks = ids
                .into_iter()
                .map(|id| {
                    tracks
                        .remove(&id)
                        .filter(|t| t.file_size > 0 && !t.file_name.is_empty())
                        .ok_or("The library changed while planning dynamic downloads.")
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut entry =
                Entry::automatic_entry(key, source.title(), policy.sources[&source], tracks);
            if let Some(old) = c.entries.iter().find(|e| e.item.key == entry.item.key) {
                entry.added_at = old.added_at;
                if old.state == Status::Paused {
                    entry.state = Status::Paused;
                } else if old.state == Status::Failed
                    && !force
                    && !old.interrupted()
                    && old.quality == entry.quality
                    && old
                        .tracks
                        .iter()
                        .map(|t| t.id)
                        .eq(entry.tracks.iter().map(|t| t.id))
                {
                    entry.state = old.state;
                    entry.error.clone_from(&old.error);
                }
            }
            entries.push(entry);
        }
        Ok(Plan {
            entries,
            budget: self.budget,
            limited: self.limited,
            free: self.free,
            unavailable: self.unavailable,
        })
    }
}

fn describe(track: &Track, source: &str, quality: Quality, bytes: u64) -> Value {
    json!({
        "id": track.id, "title":track.metadata.get("title").and_then(Value::as_str).unwrap_or(&track.file_name),
        "artist":track.metadata.get("artist").and_then(|a| a.get("name")).and_then(Value::as_str).unwrap_or_default(),
        "bytes":bytes, "source":source, "quality":quality,
    })
}

impl Plan {
    fn changed(&self, c: &Catalog) -> BTreeSet<i64> {
        let old: BTreeMap<_, _> = c.automatic_tracks().map(|t| (t.id, t)).collect();
        self.entries
            .iter()
            .flat_map(|e| &e.tracks)
            .filter_map(|t| {
                let prev = old.get(&t.id)?;
                if t.digest().is_some() {
                    return None;
                }
                (prev.file_name != t.file_name
                    || prev.file_size != t.file_size
                    || prev.metadata.get("startMs") != t.metadata.get("startMs"))
                .then_some(t.id)
            })
            .collect()
    }

    pub fn preview(&self, c: &Catalog) -> Value {
        let changed = self.changed(c);
        let mut kept = BTreeSet::new();
        let mut add = vec![];
        let mut remove = vec![];
        let mut sources = BTreeMap::new();
        let mut planned = 0;
        let mut transfer = 0;
        let mut reclaim = 0;
        for entry in &self.entries {
            let source = entry.item.key.trim_start_matches("dynamic:");
            let mut bytes = 0;
            for t in &entry.tracks {
                if c.stored.contains_key(&t.id)
                    && c.quality(t.id) == entry.quality
                    && t.matches_source(&c.digests)
                    && !changed.contains(&t.id)
                {
                    kept.insert(t.id);
                    bytes += c.stored[&t.id];
                } else {
                    let size = t.projected(entry.quality);
                    add.push(describe(t, source, entry.quality, size));
                    bytes += size;
                    transfer += size;
                }
            }
            planned += bytes;
            sources.insert(source, json!({"tracks":entry.tracks.len(),"bytes":bytes}));
        }
        for e in c.entries.iter().filter(|e| e.automatic()) {
            for t in &e.tracks {
                if !kept.contains(&t.id)
                    && let Some(&size) = c.stored.get(&t.id)
                {
                    reclaim += size;
                    remove.push(describe(
                        t,
                        e.item.key.trim_start_matches("dynamic:"),
                        c.quality(t.id),
                        size,
                    ));
                }
            }
        }
        json!({
            "add":add, "remove":remove, "kept":kept.len(), "sources":sources,
            "plannedBytes":planned, "downloadBytes":transfer, "reclaimBytes":reclaim,
            "budgetBytes":self.budget, "pinnedBytes":c.pinned_bytes(), "freeBytes":self.free,
            "spaceLimited":self.limited, "reserveBytes":SPACE_RESERVE,
            "blockedBy":self.unavailable.then_some("lowSpace"),
        })
    }

    pub fn install(mut self, next: &mut Catalog, stamp: String) {
        let chosen: BTreeSet<_> = self
            .entries
            .iter()
            .flat_map(|e| e.tracks.iter().map(|t| t.id))
            .collect();
        let retired: Vec<_> = next
            .automatic_tracks()
            .filter(|t| !chosen.contains(&t.id) && next.stored.contains_key(&t.id))
            .cloned()
            .collect();
        // Legacy servers have only names, sizes and CUE offsets. Versioned
        // replacements can keep playing the old file until publication.
        for id in self.changed(next) {
            next.stored.remove(&id);
            next.encoded.remove(&id);
            next.digests.remove(&id);
        }
        next.entries.retain(|e| !e.automatic());
        for entry in &mut self.entries {
            entry.revision = Some(stamp.clone());
        }
        next.entries.extend(self.entries);
        // Keep old, playable files until verified replacements take their space.
        // trim_dynamic drops this last entry as soon as the new set is complete.
        if !retired.is_empty() {
            next.entries.push(Entry::automatic_entry(
                PREVIOUS.into(),
                "Previous downloads",
                Quality::Original,
                retired,
            ));
        }
        next.dynamic.stamp = Some(stamp);
        next.dynamic.updated_at = Some(tonearm_listening::now_ms());
        next.dynamic.space_limited = self.limited;
    }
}

use super::super::sync::{Changes, decode};
use super::planner::{Candidate, Plan, Rankings};
use super::{BTreeMap, Catalog, Downloads, Policy, Source, Track, Value, json};
use std::sync::{Arc, PoisonError};

impl Policy {
    fn stamp(&self, changes: &Changes) -> Result<String, String> {
        let personalized = self.sources.contains_key(&Source::Discovery);
        changes.dynamic_stamp(
            personalized || self.sources.contains_key(&Source::Favourites),
            personalized || self.sources.contains_key(&Source::Frequent),
        )
    }
}

impl Downloads {
    // All requests run off the webview thread and outside the catalogue lock.
    // Re-check the account generation and usage policy between batches.
    fn request_dynamic(
        &self,
        generation: u64,
        p: &Policy,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        {
            let state = self.lock();
            self.validate(&state, &self.account)?;
            if generation != state.generation {
                return Err("Downloads changed. Preview the new selection again.".into());
            }
            if let Some(reason) = p.blocked(&state.catalog) {
                return Err(format!("Dynamic downloads are waiting ({reason})."));
            }
        }
        let method = if body.is_some() { "POST" } else { "GET" };
        self.client
            .send_json(method, path, body)
            .map_err(|e| e.to_string())
    }

    fn dynamic_stamp(&self, generation: u64, p: &Policy) -> Result<String, String> {
        let changes = decode(self.request_dynamic(generation, p, "library/changes", None)?)?;
        p.stamp(&changes)
    }

    fn make_plan(
        &self,
        catalog: &Catalog,
        generation: u64,
        p: &Policy,
        stamp: &str,
        force: bool,
    ) -> Result<Plan, String> {
        let mut rankings = Rankings::new();
        for &source in p.sources.keys() {
            let list: Vec<Candidate> = if source == Source::Discovery {
                let mut picks = self.request_dynamic(
                    generation,
                    p,
                    "discovery/picks",
                    Some(&json!({"mode":p.discovery_mode})),
                )?;
                let entries: Vec<Value> = decode(picks["entries"].take())?;
                entries
                    .into_iter()
                    .map(|mut entry| decode(entry["track"].take()))
                    .collect::<Result<_, _>>()?
            } else {
                let route = format!("library/download-candidates?source={}", source.name());
                decode(self.request_dynamic(generation, p, &route, None)?)?
            };
            if list.len() > 5_000 {
                return Err("The server returned too many download candidates.".into());
            }
            rankings.insert(source, list);
        }
        let selection = catalog.select(p, self.space()?, rankings);
        let ids: Vec<_> = selection.ids.values().flatten().copied().collect();
        let mut tracks = BTreeMap::new();
        for chunk in ids.chunks(100) {
            let list = chunk
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let route = format!("cast/queue/tracks?ids={list}");
            let batch: Vec<Track> = decode(self.request_dynamic(generation, p, &route, None)?)?;
            for track in batch {
                tracks.insert(track.id, track);
            }
        }
        if self.dynamic_stamp(generation, p)? != stamp {
            return Err(
                "The library changed. Keeping the last dynamic downloads until the next sync."
                    .into(),
            );
        }
        selection.hydrate(catalog, p, tracks, force)
    }

    pub fn preview_dynamic(&self, account: &str, policy: Option<&Policy>) -> Result<Value, String> {
        let (generation, catalog) = {
            let s = self.lock();
            self.validate(&s, account)?;
            (s.generation, s.catalog.clone())
        };
        let plan = if let Some(policy) = policy {
            policy.validate()?;
            // Preview is an explicit metadata-only operation. No audio is transferred.
            let mut query = policy.clone();
            query.charging_only = false;
            let stamp = self.dynamic_stamp(generation, &query)?;
            self.make_plan(&catalog, generation, &query, &stamp, false)?
        } else {
            Plan {
                entries: vec![],
                budget: 0,
                limited: false,
                free: self.space()?,
                unavailable: false,
            }
        };
        let s = self.lock();
        self.validate(&s, account)?;
        if s.generation != generation {
            return Err("Downloads changed. Preview the new selection again.".into());
        }
        Ok(plan.preview(&s.catalog))
    }

    fn refresh_dynamic(&self, policy: &Policy, generation: u64, force: bool) -> Result<(), String> {
        let stamp = self.dynamic_stamp(generation, policy)?;
        let catalog = {
            let s = self.lock();
            self.validate(&s, &self.account)?;
            if generation != s.generation
                || (!force
                    && s.catalog.dynamic.stamp.as_ref() == Some(&stamp)
                    && !s.catalog.dynamic.space_limited
                    && !s
                        .catalog
                        .entries
                        .iter()
                        .any(|e| e.automatic() && e.interrupted()))
            {
                return Ok(());
            }
            s.catalog.clone()
        };
        let plan = self.make_plan(&catalog, generation, policy, &stamp, force)?;
        if plan.unavailable {
            return Err("Low storage. Free some space to replace dynamic downloads.".into());
        }
        let mut s = self.lock();
        self.validate(&s, &self.account)?;
        if generation == s.generation && policy.blocked(&s.catalog).is_none() {
            let mut next = s.catalog.clone();
            plan.install(&mut next, stamp);
            self.commit(&mut s, next, false)?;
        }
        Ok(())
    }

    // Called with sync_lock held. A blocked request is retried by the worker
    // when the power/network gate opens, even if the webview is asleep.
    pub(in crate::downloads) fn sync_dynamic(
        self: &Arc<Self>,
        account: &str,
        force: bool,
    ) -> Result<(), String> {
        let (policy, generation) = {
            let mut s = self.lock();
            self.validate(&s, account)?;
            let Some(policy) = s.catalog.dynamic.policy.clone() else {
                return Ok(());
            };
            if policy.blocked(&s.catalog).is_some() {
                s.rotation.due = true;
                drop(s);
                self.wake();
                return Ok(());
            }
            s.rotation.due = false;
            s.rotation.refreshing = true;
            (policy, s.generation)
        };
        (self.notify)(&self.account, None);
        let result = self.refresh_dynamic(&policy, generation, force);
        let mut s = self.lock();
        s.rotation.refreshing = false;
        if s.closed {
            return Ok(());
        }
        let changed = s.generation != generation;
        if !changed {
            if s.catalog.blocked_dynamic().is_some() {
                s.rotation.due = true;
            } else {
                s.rotation.error = result.as_ref().err().cloned();
            }
        } else if result.is_ok() && s.catalog.dynamic.stamp.is_some() {
            s.rotation.error = None;
        }
        drop(s);
        (self.notify)(&self.account, None);
        self.wake();
        result
    }

    pub(in crate::downloads) fn plan_when_ready(self: &Arc<Self>) {
        let _guard = self
            .sync_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.lock().rotation.due {
            let _ = self.sync_dynamic(&self.account, false);
        }
    }
}

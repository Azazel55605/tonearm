//! Reconcile saved collections with complete server snapshots. Never hold the
//! download mutex during HTTP, or apply stale results over a user edit.
use super::{Downloads, Entry, Item, Status, Track, wifi_available};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use url::form_urlencoded::Serializer;

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Changes {
    instance: String,
    revision: i64,
    scanning: bool,
    favourites: i64,
    playlists: i64,
    mixes: i64,
    day: i64,
}
impl Changes {
    fn stamp(&self, item: &Item) -> String {
        let stamp = format!("{}:{}", self.instance, self.revision);
        match item.kind.as_str() {
            "playlist" => format!("{stamp}:{}", self.playlists),
            "favourites" => format!("{stamp}:{}", self.favourites),
            "mix" => format!("{stamp}:{}:{}:{}", self.favourites, self.mixes, self.day),
            _ => stamp,
        }
    }
}

fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("Incomplete download list from the server. {e}"))
}

impl Downloads {
    fn get(&self, path: &str) -> Result<Value, String> {
        {
            let s = self.lock();
            if s.closed
                || s.catalog.settings.offline_mode
                || (s.catalog.settings.wifi_only && !wifi_available())
            {
                return Err("Download sync is paused.".into());
            }
        }
        self.client
            .send_json("GET", path, None)
            .map_err(|e| e.to_string())
    }

    fn folder(&self, root: i64, path: &str) -> Result<Vec<Track>, String> {
        let mut tracks = Vec::new();
        loop {
            let query = Serializer::new(String::new())
                .append_pair("root", &root.to_string())
                .append_pair("path", path)
                .append_pair("offset", &tracks.len().to_string())
                .finish();
            let page: Vec<Track> = decode(self.get(&format!("library/folders/tracks?{query}"))?)?;
            let n = page.len();
            if n > 0
                && tracks
                    .last()
                    .is_some_and(|t: &Track| t.id == page[n - 1].id)
            {
                return Err("The server repeated a page of folder tracks.".into());
            }
            tracks.extend(page);
            if n < 5000 {
                return Ok(tracks);
            }
        }
    }

    fn collection(&self, item: &mut Item) -> Result<Vec<Track>, String> {
        let (kind, id) = item.key.split_once(':').unwrap_or((&item.key, ""));
        let invalid = "Invalid saved collection.";
        let tracks = match kind {
            "folder" => {
                let (root, path) = id.split_once(':').ok_or(invalid)?;
                let tracks = self.folder(root.parse().map_err(|_| invalid)?, path)?;
                item.subtitle = match tracks.len() {
                    1 => "1 track".into(),
                    n => format!("{n} tracks"),
                };
                item.artwork_id = tracks.iter().find_map(Track::artwork_id);
                tracks
            }
            "library" => {
                #[derive(Deserialize)]
                struct Root {
                    #[serde(rename = "rootId")]
                    id: i64,
                }
                let roots: Vec<Root> = decode(self.get("library/folders")?["folders"].take())?;
                let mut tracks = Vec::new();
                for root in roots {
                    tracks.extend(self.folder(root.id, "")?);
                }
                tracks
            }
            "favourites" => {
                #[derive(Deserialize)]
                struct Favourite {
                    item: Track,
                }
                let rows: Vec<Favourite> =
                    decode(self.get("favourites?kind=track")?["items"].take())?;
                rows.into_iter().map(|f| f.item).collect()
            }
            "mix" | "playlist"
                if !id.is_empty()
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) =>
            {
                let route = if kind == "mix" { "mixes" } else { "playlists" };
                let mut data = self.get(&format!("{route}/{id}"))?;
                if kind == "mix" {
                    if let Some(name) = data["mix"]["name"].as_str() {
                        item.title = name.into();
                    }
                    decode(data["tracks"].take())?
                } else {
                    if let Some(name) = data["name"].as_str() {
                        item.title = name.into();
                    }
                    let entries: Vec<Value> = decode(data["entries"].take())?;
                    let mut tracks = vec![];
                    for mut entry in entries {
                        let t = entry.get_mut("track").ok_or(invalid)?;
                        if !t.is_null() {
                            tracks.push(decode(t.take())?);
                        }
                    }
                    tracks
                }
            }
            "album" | "artist" if id.parse::<i64>().is_ok() => {
                if kind == "album" {
                    decode(self.get(&format!("albums/{id}"))?["tracks"].take())?
                } else {
                    decode(self.get(&format!("artists/{id}/tracks"))?)?
                }
            }
            _ => return Err(invalid.into()),
        };
        let files: Vec<_> = tracks
            .into_iter()
            .filter(|t| !tonearm_core::is_provider_id(t.id))
            .collect();
        if matches!(kind, "mix" | "favourites") {
            item.artwork_id = files.iter().find_map(Track::artwork_id);
        }
        Ok(files)
    }

    pub fn sync(self: &Arc<Self>, account: &str, force: bool) -> Result<(), String> {
        let Ok(_guard) = self.sync_lock.try_lock() else {
            return Ok(());
        };
        let generation = {
            let s = self.lock();
            self.validate(&s, account)?;
            if s.catalog.settings.offline_mode
                || s.catalog.paused
                || (s.catalog.settings.wifi_only && !wifi_available())
                || !s.catalog.entries.iter().any(|e| {
                    e.interrupted() || (e.item.kind != "track" && e.state != Status::Paused)
                })
            {
                return Ok(());
            }
            s.generation
        };
        let changes: Changes = decode(self.get("library/changes")?)?;
        if changes.scanning {
            return Ok(());
        }
        let pending: Vec<_> = {
            let s = self.lock();
            if s.generation != generation {
                return Ok(());
            }
            s.catalog
                .entries
                .iter()
                .filter(|e| e.item.kind != "track" && e.state != Status::Paused)
                .filter_map(|e| {
                    let stamp = changes.stamp(&e.item);
                    (force || e.revision.as_ref() != Some(&stamp)).then(|| (e.item.clone(), stamp))
                })
                .collect()
        };
        if pending.is_empty() {
            // A successful authenticated probe is enough to resume interrupted
            // audio even if no collection's membership has changed.
            if self.lock().catalog.entries.iter().any(Entry::interrupted) {
                return self.publish_sync(account, generation, force, vec![], None);
            }
            return Ok(());
        }
        let mut loaded = Vec::new();
        let mut problem = None;
        for (mut item, stamp) in pending {
            if self.lock().generation != generation {
                return Ok(());
            }
            match self.collection(&mut item) {
                Ok(tracks)
                    if !tracks.is_empty()
                        || matches!(item.kind.as_str(), "mix" | "favourites" | "playlist") =>
                {
                    loaded.push((item, tracks, stamp));
                }
                Ok(_) => {
                    problem = Some(format!(
                        "{} is empty on the server. Kept the saved tracks.",
                        item.title
                    ));
                }
                Err(e) => problem = Some(format!("Couldn't sync {}. {e}", item.title)),
            }
        }
        // A scan, removal or change to a paged list invalidates this snapshot.
        let after: Changes = decode(self.get("library/changes")?)?;
        if after.scanning
            || loaded
                .iter()
                .any(|(item, _, stamp)| after.stamp(item) != *stamp)
        {
            return Ok(());
        }
        self.publish_sync(account, generation, force, loaded, problem)
    }

    fn publish_sync(
        self: &Arc<Self>,
        account: &str,
        generation: u64,
        force: bool,
        loaded: Vec<(Item, Vec<Track>, String)>,
        mut problem: Option<String>,
    ) -> Result<(), String> {
        let mut s = self.lock();
        self.validate(&s, account)?;
        if s.generation != generation || s.catalog.settings.offline_mode {
            return Ok(());
        }
        let mut next = s.catalog.clone();
        let mut changed = false;
        for entry in next.entries.iter_mut().filter(|e| e.interrupted()) {
            entry.state = Status::Waiting;
            entry.error = None;
            changed = true;
        }
        for (item, tracks, stamp) in loaded {
            let key = item.key.clone();
            if let Err(e) = next.add(item, tracks) {
                problem = Some(e);
                continue;
            }
            if let Some(entry) = next.entries.iter_mut().find(|e| e.item.key == key) {
                entry.revision = Some(stamp);
                if entry.state == Status::Failed && force {
                    entry.state = Status::Waiting;
                    entry.error = None;
                }
                changed = true;
            }
        }
        if changed {
            self.commit(&mut s, next, false)?;
        }
        let notify = changed || problem != s.sync_error;
        s.sync_error = problem;
        drop(s);
        if notify {
            (self.notify)(&self.account, None);
        }
        self.wake();
        Ok(())
    }
}

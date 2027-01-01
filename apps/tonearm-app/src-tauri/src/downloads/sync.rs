//! Reconcile saved collections with complete server snapshots. Never hold the
//! download mutex during HTTP, or apply stale results over a user edit.
use super::{Downloads, Item, Status, Track, wifi_available};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use url::form_urlencoded::Serializer;

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct FolderMove {
    revision: i64,
    from_root: i64,
    from_path: String,
    to_root: i64,
    to_path: String,
}
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct FileMove {
    revision: i64,
    track_id: i64,
    start_ms: i64,
    size: u64,
    from_root: i64,
    from_file: String,
    to_root: i64,
    to_name: String,
    to_file: String,
}

impl FileMove {
    fn apply(&self, track: &mut Track) -> bool {
        let folder = track.metadata.get("folder");
        let Some(folder) = folder else { return false };
        let (old, name) = self
            .from_file
            .rsplit_once('/')
            .unwrap_or(("", &self.from_file));
        if track.id != self.track_id
            || track.file_size != self.size
            || track.file_name != name
            || folder["rootId"] != self.from_root
            || folder["path"] != old
            || track
                .metadata
                .get("startMs")
                .and_then(Value::as_i64)
                .unwrap_or_default()
                != self.start_ms
        {
            return false;
        }
        let (path, name) = self.to_file.rsplit_once('/').unwrap_or(("", &self.to_file));
        name.clone_into(&mut track.file_name);
        track.metadata.remove("path");
        track.metadata.insert(
            "folder".into(),
            serde_json::json!({"rootId":self.to_root,"rootName":self.to_name,"path":path}),
        );
        true
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Changes {
    #[serde(default, rename = "fileMoves")]
    files: Vec<FileMove>,
    #[serde(default, rename = "folderMoves")]
    moves: Vec<FolderMove>,
    instance: String,
    revision: i64,
    scanning: bool,
    favourites: i64,
    playlists: i64,
    mixes: i64,
    day: i64,
}
impl Changes {
    pub(super) fn dynamic_stamp(&self, favourites: bool, history: bool) -> Result<String, String> {
        if self.scanning {
            return Err(
                "The library is scanning. Dynamic downloads will refresh after the scan.".into(),
            );
        }
        Ok(format!(
            "{}:{}:{}:{}:{}",
            self.instance,
            self.revision,
            if favourites { self.favourites } else { 0 },
            if history { self.mixes } else { 0 },
            if history { self.day } else { 0 }
        ))
    }

    fn relocate(&self, catalog: &mut super::Catalog) -> bool {
        if self.files.is_empty() && self.moves.is_empty() {
            return false;
        }
        if catalog
            .moves_through
            .as_ref()
            .is_some_and(|(instance, _)| instance != &self.instance)
        {
            // A reinstalled server may have entirely different files under reused IDs.
            catalog.moves_through = Some((self.instance.clone(), self.revision));
            return true;
        }
        let mut files = std::collections::HashMap::<i64, Vec<_>>::new();
        for m in &self.files {
            files.entry(m.track_id).or_default().push(m);
        }
        let mut keys: std::collections::HashSet<_> =
            catalog.entries.iter().map(|e| e.item.key.clone()).collect();
        for entry in &mut catalog.entries {
            let stamp = entry.revision.as_deref().and_then(|v| v.split_once(':'));
            if stamp.is_some_and(|(server, _)| server != self.instance) {
                continue;
            }
            let revision = stamp
                .and_then(|(_, v)| v.split(':').next()?.parse::<i64>().ok())
                .unwrap_or_default();
            let mut moved = false;
            for t in &mut entry.tracks {
                if let Some(steps) = files.get(&t.id) {
                    for m in steps.iter().filter(|m| m.revision > revision) {
                        moved |= m.apply(t);
                    }
                }
            }
            if entry.item.kind != "folder" || (stamp.is_none() && !moved) {
                continue;
            }
            let item = &mut entry.item;
            for m in self
                .moves
                .iter()
                .filter(|m| m.revision > revision && m.revision <= self.revision)
            {
                let prefix = format!("folder:{}:{}", m.from_root, m.from_path);
                if let Some(tail) = item
                    .key
                    .strip_prefix(&prefix)
                    .filter(|s| s.is_empty() || s.starts_with('/'))
                {
                    let path = format!("{}{tail}", m.to_path);
                    let next = format!("folder:{}:{path}", m.to_root);
                    if keys.contains(&next) {
                        continue;
                    }
                    keys.remove(&item.key);
                    keys.insert(next.clone());
                    item.key = next;
                    if let Some(name) = path.rsplit('/').next() {
                        name.clone_into(&mut item.title);
                    }
                }
            }
        }
        catalog.moves_through = Some((self.instance.clone(), self.revision));
        true
    }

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

pub(super) fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("Incomplete download list from the server. {e}"))
}

type Refreshed = (Item, Vec<Track>, String);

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

    // Pinned singles have no parent collection to refresh their source.
    // Resolve them in batches once per library revision. A missing original
    // must keep its own saved copy even if it is absent from the server.
    fn singles(
        &self,
        generation: u64,
        changes: &Changes,
        force: bool,
    ) -> Result<Vec<Refreshed>, String> {
        let songs: Vec<_> = {
            let s = self.lock();
            s.catalog
                .entries
                .iter()
                .filter(|e| e.item.kind == "track" && e.state != Status::Paused)
                .filter(|e| force || e.revision.as_ref() != Some(&changes.stamp(&e.item)))
                .filter_map(|e| Some((e.item.clone(), e.tracks.first()?.clone())))
                .collect()
        };
        let mut updated = vec![];
        for batch in songs.chunks(100) {
            if self.lock().generation != generation {
                return Ok(vec![]);
            }
            let ids = batch
                .iter()
                .map(|(_, t)| t.id.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let tracks: Vec<Track> = decode(self.get(&format!("cast/queue/tracks?ids={ids}"))?)?;
            for (item, old) in batch {
                let new = tracks
                    .iter()
                    .find(|t| {
                        t.id == old.id
                            && t.file_name == old.file_name
                            && t.metadata.get("startMs") == old.metadata.get("startMs")
                            && old.metadata.get("folder").is_none_or(|folder| {
                                t.metadata.get("folder").is_some_and(|f| {
                                    f["rootId"] == folder["rootId"] && f["path"] == folder["path"]
                                })
                            })
                            && (t.digest().is_some()
                                || (t.file_size == old.file_size && t.album_id() == old.album_id()))
                    })
                    .unwrap_or(old);
                updated.push((item.clone(), vec![new.clone()], changes.stamp(item)));
            }
        }
        Ok(updated)
    }

    pub fn sync(self: &Arc<Self>, account: &str, force: bool) -> Result<(), String> {
        let Ok(_guard) = self.sync_lock.try_lock() else {
            return Ok(());
        };
        self.sync_pinned(account, force)?;
        self.sync_dynamic(account, force)?;
        self.sync_lyrics()
    }

    fn sync_lyrics(&self) -> Result<(), String> {
        let (generation, pending) = {
            let s = self.lock();
            if s.catalog.paused || s.catalog.pending_lyrics.is_empty() {
                return Ok(());
            }
            let ids = s
                .catalog
                .entries
                .iter()
                .filter(|e| e.state != Status::Paused)
                .flat_map(|e| &e.tracks)
                .filter(|t| {
                    s.catalog.pending_lyrics.contains(&t.id) && t.matches_source(&s.catalog.digests)
                })
                .map(|t| t.id)
                .collect::<std::collections::BTreeSet<_>>();
            (s.generation, ids)
        };
        let mut finished = vec![];
        for id in pending {
            {
                let s = self.lock();
                if s.generation != generation {
                    return Ok(());
                }
                if !Self::can_save_extra(&s, id) {
                    continue;
                }
            }
            let data = match self.client.get_json(&format!("tracks/{id}/lyrics")) {
                Ok(data) => Some(data),
                // A missing *track* must keep its offline copy. Confirm the
                // track still exists before deleting its last saved lyrics.
                Err(tonearm_client::ClientError::Server { status: 404, .. })
                    if self.client.get_json(&format!("tracks/{id}")).is_ok() =>
                {
                    None
                }
                Err(tonearm_client::ClientError::Network(_)) => break,
                Err(_) => continue,
            };
            let s = self.lock();
            if s.generation != generation {
                return Ok(());
            }
            if self.write_lyrics(&s, id, data.as_ref()) {
                finished.push(id);
            }
        }
        let mut s = self.lock();
        if !finished.is_empty() && !s.closed && s.generation == generation {
            for id in finished {
                s.catalog.pending_lyrics.remove(&id);
            }
            crate::save_json(&self.dir.join("catalog.json"), &s.catalog)?;
        }
        Ok(())
    }

    fn sync_pinned(self: &Arc<Self>, account: &str, force: bool) -> Result<(), String> {
        let (mut generation, since) = {
            let s = self.lock();
            self.validate(&s, account)?;
            if s.catalog.settings.offline_mode
                || s.catalog.paused
                || (s.catalog.settings.wifi_only && !wifi_available())
                || !s.catalog.entries.iter().any(|e| !e.automatic())
                    && s.catalog.materials.is_empty()
            {
                return Ok(());
            }
            (
                s.generation,
                s.catalog.moves_through.as_ref().map_or(0, |(_, n)| *n),
            )
        };
        let changes: Changes = decode(self.get(&format!("library/changes?since={since}"))?)?;
        if changes.scanning {
            return Ok(());
        }
        if !changes.files.is_empty() || !changes.moves.is_empty() {
            let mut s = self.lock();
            if s.generation != generation || s.catalog.settings.offline_mode {
                return Ok(());
            }
            let mut next = s.catalog.clone();
            if changes.relocate(&mut next) {
                self.commit(&mut s, next, false)?;
                generation = s.generation;
                drop(s);
                (self.notify)(&self.account, None);
            }
        }
        let pending: Vec<_> = {
            let s = self.lock();
            if s.generation != generation {
                return Ok(());
            }
            s.catalog
                .entries
                .iter()
                .filter(|e| !e.automatic() && e.item.kind != "track" && e.state != Status::Paused)
                .filter_map(|e| {
                    let stamp = changes.stamp(&e.item);
                    (force || e.revision.as_ref() != Some(&stamp)).then(|| (e.item.clone(), stamp))
                })
                .collect()
        };
        let mut problem = None;
        let mut loaded = match self.singles(generation, &changes, force) {
            Ok(tracks) => tracks,
            Err(e) => {
                problem = Some(format!("Couldn't refresh saved tracks. {e}"));
                vec![]
            }
        };
        if pending.is_empty() && loaded.is_empty() && problem.is_none() {
            // A successful authenticated probe is enough to resume interrupted
            // audio even if no collection's membership has changed.
            let retry = {
                let s = self.lock();
                s.catalog
                    .entries
                    .iter()
                    .any(|e| !e.automatic() && e.interrupted())
                    || (force && !s.catalog.materials.is_empty())
            };
            if retry {
                return self.publish_sync(account, generation, force, vec![], None);
            }
            return Ok(());
        }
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
        loaded: Vec<Refreshed>,
        mut problem: Option<String>,
    ) -> Result<(), String> {
        let mut s = self.lock();
        self.validate(&s, account)?;
        if s.generation != generation || s.catalog.settings.offline_mode {
            return Ok(());
        }
        let mut next = s.catalog.clone();
        let mut changed = false;
        for entry in next
            .entries
            .iter_mut()
            .filter(|e| !e.automatic() && e.interrupted())
        {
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
        if force && !next.materials.is_empty() {
            next.refresh_materials();
            changed = true;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn confirmed_moves_rekey_nested_folders_and_keep_downloaded_cue_audio() {
        let mut catalog = super::super::Catalog::default();
        for key in ["folder:1:Album/CD1", "folder:1:Album2", "track:42"] {
            let info=decode(json!({"key":key,"kind":key.split(':').next(),"title":"CD1","subtitle":"","artworkId":null,"seed":"a"})).unwrap();
            let tracks=decode(json!([{"id":42,"fileName":"old.flac","fileSize":120,"startMs":3000,"folder":{"rootId":1,"rootName":"Music","path":"Album/CD1"}}])).unwrap();
            catalog.add(info, tracks).unwrap();
        }
        catalog.stored.insert(42, 120);
        let change:Changes=decode(json!({"instance":"mine","revision":6,"scanning":false,"favourites":0,"playlists":0,"mixes":0,"day":1,
            "folderMoves":[{"revision":5,"fromRoot":1,"fromPath":"Album","toRoot":2,"toPath":"Moved"}],
            "fileMoves":[{"revision":4,"trackId":42,"startMs":3000,"size":120,"fromRoot":1,"fromFile":"Album/CD1/old.flac","toRoot":2,"toName":"Other","toFile":"Moved/CD1/new.flac"}]})).unwrap();
        assert!(change.relocate(&mut catalog));
        assert_eq!(catalog.entries[0].item.key, "folder:2:Moved/CD1");
        assert_eq!(catalog.entries[1].item.key, "folder:1:Album2");
        assert_eq!(catalog.entries[2].tracks[0].file_name, "new.flac");
        assert_eq!(
            catalog.entries[2].tracks[0].metadata["folder"]["path"],
            "Moved/CD1"
        );
        assert_eq!(catalog.stored.get(&42), Some(&120));
    }
}

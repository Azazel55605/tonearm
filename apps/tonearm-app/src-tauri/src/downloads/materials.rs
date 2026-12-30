//! Optional, account-scoped offline copies. The audio worker always gets first
//! choice. An incomplete booklet must never mark a music download as failed.
use super::{Catalog, Downloads, State, Track, allowed, wifi_available};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use tonearm_library::materials::{Item, MAX_ITEMS, valid_key};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Pack {
    waiting: bool,
    error: Option<String>,
    release_id: Option<String>,
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    album_id: i64,
    release_id: Option<String>,
    archive_status: String,
    items: Vec<Item>,
}

fn file(dir: &Path, album: i64, id: &str) -> PathBuf {
    dir.join(format!("material-{album}-{id}.extra"))
}

impl Track {
    pub(super) fn album_id(&self) -> Option<i64> {
        self.metadata
            .get("album")?
            .get("id")?
            .as_i64()
            .filter(|id| *id > 0)
    }
}

impl Catalog {
    pub(super) fn check_materials(&mut self, dir: &Path) -> std::collections::BTreeSet<PathBuf> {
        let mut files = std::collections::BTreeSet::new();
        for (&album, pack) in &mut self.materials {
            pack.items.retain(|i| {
                let path = file(dir, album, &i.id);
                if valid_key(&i.id)
                    && path
                        .metadata()
                        .is_ok_and(|m| m.is_file() && Some(m.len()) == i.bytes)
                {
                    files.insert(path);
                    true
                } else {
                    pack.waiting = true;
                    false
                }
            });
        }
        files
    }

    pub(super) fn material_bytes(&self) -> u64 {
        self.materials
            .values()
            .flat_map(|m| &m.items)
            .filter_map(|i| i.bytes)
            .fold(0, u64::saturating_add)
    }

    pub(super) fn request_materials(&mut self, album: i64, value: bool) -> Result<(), String> {
        if value {
            if album <= 0
                || !self
                    .entries
                    .iter()
                    .flat_map(|e| &e.tracks)
                    .any(|t| t.album_id() == Some(album))
            {
                return Err("Download music from this album first.".into());
            }
            let pack = self.materials.entry(album).or_default();
            pack.waiting = true;
            pack.error = None;
        } else {
            self.materials.remove(&album);
        }
        Ok(())
    }

    pub(super) fn refresh_materials(&mut self) {
        for pack in self.materials.values_mut() {
            pack.waiting = true;
            pack.error = None;
        }
    }

    pub(super) fn next_materials(&self) -> Option<i64> {
        if self.paused || self.settings.offline_mode {
            return None;
        }
        self.materials.iter().find_map(|(&id, pack)| {
            (pack.waiting
                && self
                    .entries
                    .iter()
                    .flat_map(|e| &e.tracks)
                    .any(|t| t.album_id() == Some(id) && self.stored.contains_key(&t.id)))
            .then_some(id)
        })
    }

    pub(super) fn clean_materials(&self, old: &Self, dir: &Path) {
        for (&album, pack) in &old.materials {
            for item in &pack.items {
                if valid_key(&item.id)
                    && !self
                        .materials
                        .get(&album)
                        .is_some_and(|p| p.items.iter().any(|i| i.id == item.id))
                {
                    let _ = std::fs::remove_file(file(dir, album, &item.id));
                }
            }
        }
    }

    pub(super) fn material_state(&self) -> Value {
        let items = self.materials.iter().map(|(album, pack)| {
            let size = pack.items.iter().filter_map(|i| i.bytes).sum::<u64>();
            let state = json!({
                "bytes":size,"count":pack.items.len(),"waiting":pack.waiting,"error":pack.error
            });
            (album.to_string(), state)
        });
        Value::Object(items.collect())
    }
}

fn current(s: &State, album: i64, generation: u64) -> bool {
    s.generation == generation
        && !s.closed
        && s.storage_error.is_none()
        && !s.catalog.paused
        && !s.catalog.settings.offline_mode
        && s.catalog.materials.get(&album).is_some_and(|p| p.waiting)
        && allowed()
        && (!s.catalog.settings.wifi_only || wifi_available())
}

impl Downloads {
    fn store_page(&self, album: i64, mut item: Item, generation: u64) -> Result<(), String> {
        let within_limit = |s: &State, size: u64| {
            s.catalog.settings.limit_bytes.is_none_or(|limit| {
                s.catalog
                    .stored
                    .values()
                    .copied()
                    .fold(s.catalog.material_bytes(), u64::saturating_add)
                    .saturating_add(size)
                    <= limit
            })
        };
        if !within_limit(&self.lock(), item.bytes.unwrap_or(1)) {
            return Err("Download storage limit reached.".into());
        }
        let path = format!("albums/{album}/materials/{}", item.id);
        let (bytes, _) = self.client.get_bytes(&path).map_err(|e| e.to_string())?;
        if !item.valid(&bytes) {
            return Err("Unreadable album material.".into());
        }
        let size = bytes.len() as u64;
        item.bytes = Some(size);
        if !within_limit(&self.lock(), size) {
            return Err("Download storage limit reached.".into());
        }
        let mut tmp = tempfile::Builder::new()
            .prefix(".transfer-")
            .tempfile_in(&self.dir)
            .map_err(|e| e.to_string())?;
        tmp.write_all(&bytes).map_err(|e| e.to_string())?;
        let mut s = self.lock();
        if !current(&s, album, generation) {
            return Ok(());
        }
        tmp.persist(file(&self.dir, album, &item.id))
            .map_err(|e| e.to_string())?;
        if let Some(pack) = s.catalog.materials.get_mut(&album) {
            pack.items.push(item);
        }
        drop(s);
        (self.notify)(&self.account, None);
        Ok(())
    }

    fn fetch_materials(&self, album: i64, generation: u64) -> Result<(), String> {
        let data = self
            .client
            .get_json(&format!("albums/{album}/materials?archive=true"))
            .map_err(|e| e.to_string())?;
        let manifest: Manifest =
            serde_json::from_value(data).map_err(|_| "Update the server for album material.")?;
        if manifest.album_id != album
            || manifest.items.len() > MAX_ITEMS * 2
            || manifest.items.iter().any(|i| !valid_key(&i.id))
        {
            return Err("Invalid album material list.".into());
        }
        let mut error = matches!(manifest.archive_status.as_str(), "unavailable" | "stale")
            .then(|| "The online archive could not be refreshed.".to_owned());
        {
            let mut s = self.lock();
            if !current(&s, album, generation) {
                return Ok(());
            }
            let Some(pack) = s.catalog.materials.get_mut(&album) else {
                return Ok(());
            };
            let preserve_pages = manifest.archive_status == "unavailable"
                && pack.release_id.is_some()
                && pack.release_id == manifest.release_id;
            pack.release_id = manifest.release_id;
            pack.items.retain(|i| {
                let path = file(&self.dir, album, &i.id);
                if (manifest.items.iter().any(|m| m.id == i.id)
                    || (preserve_pages && i.source == "coverArtArchive"))
                    && path.metadata().is_ok_and(|m| Some(m.len()) == i.bytes)
                {
                    return true;
                }
                if valid_key(&i.id) {
                    let _ = std::fs::remove_file(path);
                }
                false
            });
        }
        for item in &manifest.items {
            {
                let s = self.lock();
                if !current(&s, album, generation) {
                    return Ok(());
                }
                if s.catalog.materials[&album]
                    .items
                    .iter()
                    .any(|i| i.id == item.id)
                {
                    continue;
                }
            }
            if let Err(message) = self.store_page(album, item.clone(), generation) {
                let stop =
                    message.starts_with("Download storage") || message.starts_with("Can't reach");
                error = Some(message);
                if stop {
                    break;
                }
            }
        }
        let mut s = self.lock();
        if current(&s, album, generation)
            && let Some(pack) = s.catalog.materials.get_mut(&album)
        {
            pack.items.sort_by_cached_key(|i| {
                manifest
                    .items
                    .iter()
                    .position(|m| m.id == i.id)
                    .unwrap_or(usize::MAX)
            });
        }
        error.map_or(Ok(()), Err)
    }

    pub(super) fn transfer_materials(&self, album: i64, generation: u64) {
        let result = self.fetch_materials(album, generation);
        let mut s = self.lock();
        if !current(&s, album, generation) {
            return;
        }
        if let Some(pack) = s.catalog.materials.get_mut(&album) {
            pack.waiting = false;
            pack.error = result.err();
        }
        if let Err(e) = crate::save_json(&self.dir.join("catalog.json"), &s.catalog) {
            s.storage_error = Some(e);
        }
        drop(s);
        (self.notify)(&self.account, None);
    }

    pub(crate) fn material(&self, album: i64, id: &str) -> Option<Vec<u8>> {
        let item = {
            let s = self.lock();
            if s.closed || !valid_key(id) {
                return None;
            }
            s.catalog
                .materials
                .get(&album)?
                .items
                .iter()
                .find(|i| i.id == id)?
                .clone()
        };
        let bytes = std::fs::read(file(&self.dir, album, id)).ok()?;
        item.valid(&bytes).then_some(bytes)
    }

    pub(crate) fn offline_extras(&self, path: &str) -> Option<Value> {
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        if let Some(album) = route
            .strip_prefix("albums/")
            .and_then(|p| p.strip_suffix("/materials"))
            .and_then(|v| v.parse::<i64>().ok())
        {
            let s = self.lock();
            let pack = s.catalog.materials.get(&album);
            if pack.is_none()
                && !s
                    .catalog
                    .entries
                    .iter()
                    .flat_map(|e| &e.tracks)
                    .any(|t| t.album_id() == Some(album) && s.catalog.stored.contains_key(&t.id))
            {
                return None;
            }
            return Some(json!({
                "albumId":album, "archiveStatus":"offline",
                "releaseId":pack.and_then(|p|p.release_id.as_ref()),
                "items":pack.map_or(&[][..],|p|p.items.as_slice())
            }));
        }
        let id = route.strip_prefix("people/").filter(|p| valid_key(p))?;
        let mut offset = 0;
        let mut limit = 100;
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "offset" => offset = value.parse::<usize>().ok()?,
                "limit" => limit = value.parse::<usize>().ok()?.clamp(1, 500),
                _ => {}
            }
        }
        let s = self.lock();
        self.validate(&s, &self.account).ok()?;
        let credit = |track: &Track| {
            track
                .metadata
                .get("credits")?
                .as_array()?
                .iter()
                .find(|c| c["personId"] == id)
                .cloned()
        };
        let mut items = s
            .catalog
            .entries
            .iter()
            .flat_map(|e| &e.tracks)
            .filter(|t| s.catalog.stored.contains_key(&t.id) && credit(t).is_some())
            .map(|t| (t.id, t))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_values()
            .collect::<Vec<_>>();
        items.sort_by_key(|t| {
            (
                t.album_id(),
                t.metadata.get("discNumber").and_then(Value::as_i64),
                t.metadata.get("trackNumber").and_then(Value::as_i64),
                t.id,
            )
        });
        let c = credit(items.first()?)?;
        let total = items.len();
        let page = items
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|t| s.catalog.playable(t))
            .collect::<Vec<_>>();
        Some(
            json!({"id":id,"name":c["name"],"musicBrainzId":c["musicBrainzId"],"status":"local",
            "profile":null,"items":page,"offset":offset,"limit":limit,"total":total,"offline":true}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::{
        Action,
        tests::{add, stored},
    };
    use axum::{Json, Router, routing::get};
    use std::{sync::Arc, time::Duration};
    use tonearm_client::Client;

    const PAGE: &str = "1234567890abcdef1234567890abcdef";
    const PERSON: &str = "abcdef1234567890abcdef1234567890";

    async fn wait(d: &Downloads, account: &str) -> Value {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let info = &d.snapshot(account).unwrap()["materials"]["7"];
                if info["waiting"] == false {
                    return info.clone();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn album_material_is_separate_from_audio_and_offline_credits() {
        let dir = tempfile::tempdir().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let app=Router::new()
            .route("/api/v1/tracks/1/stream",get(||async{vec![0u8;8]}))
            .route("/api/v1/library/changes",get(||async{Json(json!({
                "instance":"test","revision":1,"scanning":false,"favourites":0,"playlists":0,"mixes":0,"day":1
            }))}))
            .route("/api/v1/cast/queue/tracks",get(||async{Json(json!([{
                "id":1,"fileSize":8,"fileName":"song.flac","album":{"id":7},
                "credits":[{"name":"Ada","personId":PERSON,"role":"producer"}]
            }]))}))
            .route("/api/v1/albums/7/materials",get(||async{Json(json!({
                "albumId":7,"archiveStatus":"disabled","releaseId":null,"items":[{
                   "id":PAGE,"kind":"notes","mime":"text/plain","bytes":6,"label":"Notes","source":"file","sourceUrl":null
                }]}))}))
            .route(&format!("/api/v1/albums/7/materials/{PAGE}"),get(||async{"sample"}));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let d = Downloads::open(
            dir.path(),
            Client::new(&address).unwrap(),
            "listener",
            Arc::new(|_, _| {}),
        );
        let account = &d.account;
        let apply = |a| d.apply(account, a);
        let extras = || {
            serde_json::from_value(json!({"kind":"setAlbumMaterials","albumId":7,"value":true}))
                .unwrap()
        };
        assert!(apply(extras()).is_err());
        let Action::Add { info, mut tracks } = add("track:1", &[1]) else {
            unreachable!()
        };
        tracks[0].metadata.insert("album".into(), json!({"id":7}));
        apply(Action::Add { info, tracks }).unwrap();
        stored(&d, 1).await;
        // An older individual download gets fresh credits without replacing its audio.
        assert!(d.offline_extras(&format!("people/{PERSON}")).is_none());
        d.sync(account, true).unwrap();
        assert!(d.material(7, PAGE).is_none());
        assert_eq!(
            d.offline_extras("albums/7/materials").unwrap()["items"],
            json!([])
        );
        assert_eq!(
            d.offline_extras(&format!("people/{PERSON}?limit=10"))
                .unwrap()["items"][0]["id"],
            1
        );
        apply(Action::SetLimit { bytes: Some(9) }).unwrap();
        apply(extras()).unwrap();
        assert!(
            wait(&d, account).await["error"]
                .as_str()
                .unwrap()
                .contains("limit")
        );
        assert!(d.file(1).is_some());
        apply(Action::SetLimit { bytes: None }).unwrap();
        apply(extras()).unwrap();
        let saved = wait(&d, account).await;
        assert_eq!(saved["bytes"], 6, "{saved}");
        apply(Action::SetOffline { value: true }).unwrap();
        assert_eq!(d.material(7, PAGE).unwrap(), b"sample");
        assert_eq!(
            d.offline_extras("albums/7/materials?archive=true").unwrap()["items"][0]["id"],
            PAGE
        );
        assert!(d.material(8, PAGE).is_none());
        assert!(file(&d.dir, 7, PAGE).exists());
        apply(Action::RemoveAll).unwrap();
        assert!(!file(&d.dir, 7, PAGE).exists());
        assert!(d.material(7, PAGE).is_none());
    }
}

//! Durable, account-scoped offline originals. Only a complete, verified file is published.
//! A worker owns the transfer; the webview can sleep, reload or disconnect independently.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tonearm_client::Client;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub file_name: String,
    pub file_size: u64,
    #[serde(flatten)]
    pub metadata: serde_json::Map<String, Value>,
}
impl Track {
    fn artwork_id(&self) -> Option<i64> {
        self.metadata.get("artworkId").and_then(Value::as_i64)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    key: String,
    kind: String,
    title: String,
    subtitle: String,
    artwork_id: Option<i64>,
    seed: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Waiting,
    Paused,
    Failed,
    Done,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(flatten)]
    item: Item,
    tracks: Vec<Track>,
    state: Status,
    added_at: u64,
    error: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    wifi_only: bool,
    limit_bytes: Option<u64>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            wifi_only: true,
            limit_bytes: None,
        }
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
struct Catalog {
    entries: Vec<Entry>,
    paused: bool,
    settings: Settings,
    #[serde(skip)]
    stored: BTreeMap<i64, u64>,
}
impl Catalog {
    fn add(&mut self, info: Item, mut tracks: Vec<Track>) -> Result<(), String> {
        let existing = self.entries.iter().position(|e| e.item.key == info.key);
        if existing.is_some() && !info.key.starts_with("playlist:") {
            return Ok(());
        }
        let mut seen = BTreeSet::new();
        tracks.retain(|t| seen.insert(t.id));
        if (existing.is_none() && tracks.is_empty())
            || tracks
                .iter()
                .any(|t| t.id <= 0 || tonearm_core::is_provider_id(t.id) || t.file_size == 0)
        {
            return Err("No downloadable tracks in this item.".into());
        }
        let known = self.sizes();
        if tracks
            .iter()
            .any(|t| known.get(&t.id).is_some_and(|size| *size != t.file_size))
        {
            return Err("A track changed on the server. Remove its old download first.".into());
        }
        if let Some(limit) = self.settings.limit_bytes {
            let other = self
                .entries
                .iter()
                .filter(|e| e.item.key != info.key)
                .flat_map(|e| &e.tracks);
            let projected: BTreeMap<_, _> =
                other.chain(&tracks).map(|t| (t.id, t.file_size)).collect();
            let total =
                |sizes: &BTreeMap<i64, u64>| sizes.values().copied().fold(0, u64::saturating_add);
            let after = total(&projected);
            let before = total(&known);
            if after > limit && after > before {
                return Err(format!(
                    "Storage limit reached. This needs {} more bytes and {} bytes are available.",
                    after.saturating_sub(before),
                    limit.saturating_sub(before)
                ));
            }
        }
        if let Some(index) = existing {
            let entry = &mut self.entries[index];
            if entry.state == Status::Failed
                && entry
                    .tracks
                    .iter()
                    .map(|t| t.id)
                    .ne(tracks.iter().map(|t| t.id))
            {
                entry.state = Status::Waiting;
                entry.error = None;
            }
            entry.item = info;
            entry.tracks = tracks;
        } else {
            self.entries.push(Entry {
                item: info,
                tracks,
                state: Status::Waiting,
                added_at: u64::try_from(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis(),
                )
                .unwrap_or_default(),
                error: None,
            });
        }
        Ok(())
    }
    fn sizes(&self) -> BTreeMap<i64, u64> {
        self.entries
            .iter()
            .flat_map(|e| e.tracks.iter().map(|t| (t.id, t.file_size)))
            .collect()
    }
    fn reconcile(&mut self) {
        for e in &mut self.entries {
            if e.tracks
                .iter()
                .all(|t| self.stored.get(&t.id) == Some(&t.file_size))
            {
                e.state = Status::Done;
                e.error = None;
            } else if e.state == Status::Done {
                e.state = Status::Waiting;
            }
        }
    }
    fn next(&self) -> Option<(&str, &Track)> {
        if self.paused {
            return None;
        }
        self.entries
            .iter()
            .filter(|e| e.state == Status::Waiting)
            .find_map(|e| {
                e.tracks
                    .iter()
                    .find(|t| !self.stored.contains_key(&t.id))
                    .map(|t| (e.item.key.as_str(), t))
            })
    }
}
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    Add { info: Item, tracks: Vec<Track> },
    Pause { key: String },
    Resume { key: String },
    Retry { key: String },
    Remove { key: String },
    RemoveAll,
    SetPaused { paused: bool },
    SetWifiOnly { value: bool },
    SetLimit { bytes: Option<u64> },
}
#[derive(Clone, Serialize)]
pub struct Progress {
    pub id: i64,
    pub bytes: u64,
}
pub type Notify = Arc<dyn Fn(&str, Option<Progress>) + Send + Sync>;
struct Active {
    sequence: u64,
    key: String,
    progress: Progress,
}
struct State {
    catalog: Catalog,
    active: Option<Active>,
    sequence: u64,
    running: bool,
    closed: bool,
    storage_error: Option<String>,
    waiting_wifi: bool,
    owner: Option<fs::File>,
}
pub struct Downloads {
    dir: PathBuf,
    account: String,
    client: Client,
    state: Mutex<State>,
    changed: Condvar,
    notify: Notify,
}
impl std::fmt::Debug for Downloads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Downloads").finish_non_exhaustive()
    }
}
fn audio_path(dir: &Path, id: i64) -> PathBuf {
    dir.join(format!("{id}.audio"))
}
fn read_catalog(dir: &Path) -> Result<Catalog, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut catalog: Catalog = match fs::read(dir.join("catalog.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("Cannot read the downloads index: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Catalog::default(),
        Err(e) => return Err(e.to_string()),
    };
    let sizes = catalog.sizes();
    for file in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = file.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|ext| ext == "audio") {
            let id = path
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|s| s.parse::<i64>().ok());
            if let Some((id, size)) = id.and_then(|id| sizes.get(&id).map(|size| (id, *size)))
                && fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == size)
            {
                catalog.stored.insert(id, size);
            } else {
                fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        } else if path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with(".transfer-"))
        {
            let _ = fs::remove_file(path);
        }
    }
    catalog.reconcile();
    Ok(catalog)
}
impl Downloads {
    pub fn open(root: &Path, client: Client, username: &str, notify: Notify) -> Arc<Self> {
        let account = json!([client.base_url(), username]).to_string();
        let mut hash = String::with_capacity(64);
        for b in Sha256::digest(account.as_bytes()) {
            let _ = write!(hash, "{b:02x}");
        }
        let dir = root.join(hash);
        let owner = (|| {
            fs::create_dir_all(&dir)?;
            let lock = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join("writer.lock"))?;
            lock.try_lock().map_err(std::io::Error::from)?;
            Ok::<_, std::io::Error>(lock)
        })();
        let result = owner
            .as_ref()
            .map_err(|e| format!("Cannot open the downloads folder for writing: {e}"))
            .and_then(|_| read_catalog(&dir));
        let storage_error = result.as_ref().err().cloned();
        let library = Arc::new(Self {
            dir,
            account,
            client,
            state: Mutex::new(State {
                catalog: result.unwrap_or_default(),
                storage_error,
                active: None,
                sequence: 0,
                running: false,
                closed: false,
                waiting_wifi: false,
                owner: owner.ok(),
            }),
            changed: Condvar::new(),
            notify,
        });
        library.wake();
        library
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn validate(&self, s: &State, account: &str) -> Result<(), String> {
        if self.account != account || s.closed {
            return Err("The active library changed.".into());
        }
        if let Some(e) = &s.storage_error {
            return Err(e.clone());
        }
        Ok(())
    }
    pub fn close(&self) {
        let mut s = self.lock();
        s.closed = true;
        s.active = None;
        s.owner.take();
        self.changed.notify_all();
    }
    pub fn file(&self, id: i64) -> Option<PathBuf> {
        let s = self.lock();
        if s.closed {
            return None;
        }
        let size = s.catalog.stored.get(&id)?;
        let p = audio_path(&self.dir, id);
        fs::metadata(&p)
            .is_ok_and(|m| m.len() == *size)
            .then_some(p)
    }
    pub fn metadata(&self, id: i64) -> Option<Track> {
        let state = self.lock();
        if state.closed || !state.catalog.stored.contains_key(&id) {
            return None;
        }
        state
            .catalog
            .entries
            .iter()
            .flat_map(|e| &e.tracks)
            .find(|t| t.id == id)
            .cloned()
    }
    pub fn cast_media(
        &self,
        id: i64,
        chromecast: bool,
        policy: &tonearm_cast::upnp::Policy,
    ) -> Option<(PathBuf, crate::casting::Description)> {
        let file = self.file(id)?;
        let s = self.lock();
        let t = s
            .catalog
            .entries
            .iter()
            .flat_map(|e| &e.tracks)
            .find(|t| t.id == id)?;
        let m = &t.metadata;
        let f = m.get("format")?;
        let path = Path::new(&t.file_name);
        let cut = m.get("startMs").and_then(Value::as_u64).unwrap_or_default() > 0
            || m.get("endMs").is_some_and(|v| !v.is_null());
        let audio = crate::casting::audio_format(f);
        if !policy.accepts_original(&tonearm_cast::representation::original_mime(path), &audio)
            || tonearm_cast::representation::needs_conversion(
                path,
                f["codec"].as_str()?,
                f["sampleRate"].as_i64(),
                f["channels"].as_i64(),
                cut,
                chromecast,
            )
        {
            return None;
        }
        Some((
            file,
            crate::casting::Description {
                live: false,
                audio: Some(audio),
                title: m.get("title")?.as_str()?.into(),
                metadata: crate::casting::metadata(m),
                duration_ms: m.get("durationMs")?.as_u64()?,
                mime: policy.mime_for(&tonearm_cast::representation::original_mime(path)),
            },
        ))
    }
    pub fn tracks(&self, account: &str, key: &str) -> Result<Vec<Track>, String> {
        let s = self.lock();
        self.validate(&s, account)?;
        let entry = s
            .catalog
            .entries
            .iter()
            .find(|e| e.item.key == key)
            .ok_or("Download was removed.")?;
        Ok(entry
            .tracks
            .iter()
            .filter(|t| s.catalog.stored.contains_key(&t.id))
            .cloned()
            .collect())
    }

    pub fn snapshot(&self, account: &str) -> Result<Value, String> {
        let s = self.lock();
        self.validate(&s, account)?;
        let entries: Vec<_> = s.catalog.entries.iter().map(|entry| {
            let mut item = json!(entry.item);
            let tracks: Vec<_> = entry.tracks.iter().map(|track| {
                json!({
                    "id": track.id,
                    "bytes": track.file_size,
                    "artist": track.metadata.get("artist").and_then(|a| a.get("name")).and_then(Value::as_str).unwrap_or_default(),
                    "title": track.metadata.get("title").and_then(Value::as_str).unwrap_or(&track.file_name),
                })
            }).collect();
            item["tracks"] = Value::Array(tracks);
            item["addedAt"] = entry.added_at.into();
            item["state"] = if s.active.as_ref().is_some_and(|a| a.key == entry.item.key) {
                json!("downloading")
            } else {
                json!(entry.state)
            };
            item["failure"] = entry.error.as_ref().map_or(Value::Null, |reason| {
                let pending = entry.tracks.iter().filter(|t| !s.catalog.stored.contains_key(&t.id)).count();
                json!({"tracks": pending, "reason": reason})
            });
            item
        }).collect();
        Ok(
            json!({"entries":entries,"stored":s.catalog.stored,"partial":s.active.as_ref().map(|a|&a.progress),"paused":s.catalog.paused,"settings":s.catalog.settings,"waitingWifi":s.waiting_wifi}),
        )
    }

    pub fn apply(self: &Arc<Self>, account: &str, action: Action) -> Result<(), String> {
        let mut s = self.lock();
        self.validate(&s, account)?;
        let mut next = s.catalog.clone();
        let pausing = matches!(action, Action::Pause { .. });
        match action {
            Action::Add { info, tracks } => next.add(info, tracks)?,
            Action::Remove { key } => next.entries.retain(|e| e.item.key != key),
            Action::RemoveAll => next.entries.clear(),
            Action::Pause { key } | Action::Resume { key } | Action::Retry { key } => {
                if let Some(e) = next.entries.iter_mut().find(|e| e.item.key == key)
                    && e.state != Status::Done
                {
                    e.state = if pausing {
                        Status::Paused
                    } else {
                        Status::Waiting
                    };
                    e.error = None;
                }
            }
            Action::SetPaused { paused } => next.paused = paused,
            Action::SetWifiOnly { value } => next.settings.wifi_only = value,
            Action::SetLimit { bytes } => next.settings.limit_bytes = bytes,
        }
        let needed = next.sizes();
        next.stored.retain(|id, _| needed.contains_key(id));
        next.reconcile();
        crate::save_json(&self.dir.join("catalog.json"), &next)?;
        if let Some(active) = &s.active
            && (next.paused
                || !next.entries.iter().any(|e| {
                    e.item.key == active.key
                        && e.state == Status::Waiting
                        && e.tracks.iter().any(|t| t.id == active.progress.id)
                }))
        {
            s.active = None;
        }
        let old = std::mem::replace(&mut s.catalog, next);
        for id in old.stored.keys().filter(|id| !needed.contains_key(id)) {
            let _ = fs::remove_file(audio_path(&self.dir, *id));
            let _ = fs::remove_file(self.dir.join(format!("lyrics-{id}.json")));
        }
        let art_ids = |c: &Catalog| {
            c.entries
                .iter()
                .flat_map(|e| e.tracks.iter().filter_map(Track::artwork_id))
                .collect::<BTreeSet<_>>()
        };
        let kept = art_ids(&s.catalog);
        for id in art_ids(&old).difference(&kept) {
            let _ = fs::remove_file(self.dir.join(format!("cover-{id}.jpg")));
        }
        s.waiting_wifi = false;
        drop(s);
        (self.notify)(&self.account, None);
        self.wake();
        Ok(())
    }
    fn wake(self: &Arc<Self>) {
        let mut s = self.lock();
        self.changed.notify_all();
        if s.running || s.closed || s.storage_error.is_some() || s.catalog.next().is_none() {
            return;
        }
        s.running = true;
        let this = self.clone();
        std::thread::spawn(move || this.run());
    }
    fn run(&self) {
        loop {
            let mut s = self.lock();
            let Some((key, track)) = s
                .catalog
                .next()
                .filter(|_| !s.closed && s.storage_error.is_none())
            else {
                s.running = false;
                s.waiting_wifi = false;
                return;
            };
            if s.catalog.settings.wifi_only && !wifi_available() {
                if !s.waiting_wifi {
                    s.waiting_wifi = true;
                    (self.notify)(&self.account, None);
                }
                drop(
                    self.changed
                        .wait_timeout(s, Duration::from_secs(2))
                        .unwrap_or_else(PoisonError::into_inner),
                );
                continue;
            }
            let key = key.to_owned();
            let track = track.clone();
            s.waiting_wifi = false;
            s.sequence += 1;
            let sequence = s.sequence;
            s.active = Some(Active {
                sequence,
                key: key.clone(),
                progress: Progress {
                    id: track.id,
                    bytes: 0,
                },
            });
            drop(s);
            (self.notify)(&self.account, None);
            let result = self.transfer(&track, sequence);
            let mut s = self.lock();
            if s.active.as_ref().is_none_or(|a| a.sequence != sequence) {
                continue;
            }
            s.active = None;
            let stored = match result {
                Ok(Some(file)) => file
                    .persist(audio_path(&self.dir, track.id))
                    .map(|_| true)
                    .map_err(|e| e.to_string()),
                Ok(None) => Ok(false),
                Err(_) if s.catalog.settings.wifi_only && !wifi_available() => Ok(false),
                Err(e) => Err(e),
            };
            let complete = matches!(stored, Ok(true));
            match stored {
                Ok(true) => {
                    s.catalog.stored.insert(track.id, track.file_size);
                    s.catalog.reconcile();
                }
                Ok(false) => {}
                Err(error) => {
                    if let Some(e) = s.catalog.entries.iter_mut().find(|e| e.item.key == key) {
                        e.error = Some(error);
                        e.state = Status::Failed;
                    }
                }
            }
            if !complete
                && let Err(e) = crate::save_json(&self.dir.join("catalog.json"), &s.catalog)
            {
                s.storage_error = Some(e);
            }
            drop(s);
            (self.notify)(&self.account, None);
            if complete {
                self.save_extras(&track);
            }
        }
    }
    fn transfer(
        &self,
        track: &Track,
        sequence: u64,
    ) -> Result<Option<tempfile::NamedTempFile>, String> {
        let mut file = tempfile::Builder::new()
            .prefix(".transfer-")
            .tempfile_in(&self.dir)
            .map_err(|e| e.to_string())?;
        let mut reader = self
            .client
            .original(track.id, track.file_size)
            .map_err(|e| e.to_string())?;
        let mut bytes = 0u64;
        let mut buf = vec![0; 128 * 1024];
        let mut last = Instant::now();
        loop {
            let mut s = self.lock();
            if s.closed
                || s.active.as_ref().is_none_or(|a| a.sequence != sequence)
                || (s.catalog.settings.wifi_only && !wifi_available())
            {
                return Ok(None);
            }
            if let Some(active) = s.active.as_mut() {
                active.progress.bytes = bytes;
                if last.elapsed() >= Duration::from_millis(200) {
                    (self.notify)(&self.account, Some(active.progress.clone()));
                    last = Instant::now();
                }
            }
            drop(s);
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > track.file_size {
                return Err("The server returned more audio than expected.".into());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Cannot save audio: {e}"))?;
        }
        if bytes != track.file_size {
            return Err(format!(
                "Incomplete audio file ({bytes} of {} bytes).",
                track.file_size
            ));
        }
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        Ok(Some(file))
    }
    fn can_save_extra(state: &State, id: i64) -> bool {
        !state.closed
            && state.catalog.stored.contains_key(&id)
            && (!state.catalog.settings.wifi_only || wifi_available())
    }
    fn save_extras(&self, t: &Track) {
        if !Self::can_save_extra(&self.lock(), t.id) {
            return;
        }
        if let Some(id) = t.artwork_id() {
            let dest = self.dir.join(format!("cover-{id}.jpg"));
            if !dest.exists()
                && let Ok((bytes, _)) = self.client.get_bytes(&format!("artwork/{id}?size=512"))
                && let Ok(mut f) = tempfile::Builder::new()
                    .prefix(".transfer-")
                    .tempfile_in(&self.dir)
                && f.write_all(&bytes).is_ok()
            {
                let state = self.lock();
                if Self::can_save_extra(&state, t.id) {
                    let _ = f.persist(dest);
                }
            }
        }
        if Self::can_save_extra(&self.lock(), t.id)
            && let Ok(lyrics) = self.client.get_json(&format!("tracks/{}/lyrics", t.id))
        {
            let state = self.lock();
            if Self::can_save_extra(&state, t.id) {
                let _ = crate::save_json(&self.dir.join(format!("lyrics-{}.json", t.id)), &lyrics);
            }
        }
    }
    pub fn cover(&self, id: i64) -> Option<Vec<u8>> {
        fs::read(self.dir.join(format!("cover-{id}.jpg"))).ok()
    }
    pub fn lyrics(&self, id: i64) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.dir.join(format!("lyrics-{id}.json"))).ok()?).ok()
    }
}
fn wifi_available() -> bool {
    #[cfg(target_os = "android")]
    {
        crate::android::download_wifi()
    }
    #[cfg(not(target_os = "android"))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, extract::Path as TrackPath, routing::get};
    use tokio::sync::Notify as Gate;

    fn add(key: &str, ids: &[i64]) -> Action {
        serde_json::from_value(json!({
            "kind":"add", "info":{"key":key,"kind":key.split(':').next().unwrap(),"title":key,"subtitle":"","artworkId":null,"seed":key},
            "tracks":ids.iter().map(|id|json!({"id":id,"fileName":"song.flac","fileSize":8})).collect::<Vec<_>>(),
        })).unwrap()
    }

    async fn stored(d: &Downloads, id: i64) {
        tokio::time::timeout(Duration::from_secs(8), async {
            while d.file(id).is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn replacing_a_playlist_download_accounts_for_shared_and_in_flight_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let started = Arc::new(Gate::new());
        let release = Arc::new(Gate::new());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let route = get({
            let (started, release, requests) = (started.clone(), release.clone(), requests.clone());
            move |TrackPath(id): TrackPath<i64>| {
                let (started, release, requests) =
                    (started.clone(), release.clone(), requests.clone());
                async move {
                    requests.lock().unwrap().push(id);
                    if id == 4 {
                        started.notify_one();
                        release.notified().await;
                    }
                    [0_u8; 8].to_vec()
                }
            }
        });
        tokio::spawn(async move {
            axum::serve(
                listener,
                Router::new().route("/api/v1/tracks/{id}/stream", route),
            )
            .await
            .unwrap();
        });
        let client = Client::new(&address).unwrap();
        let account = json!([address, "listener"]).to_string();
        let open = || Downloads::open(dir.path(), client.clone(), "listener", Arc::new(|_, _| {}));
        let download = open();
        let apply = |action| download.apply(&account, action);
        let key = "playlist:mix";
        apply(add(key, &[1, 2])).unwrap();
        apply(add("album:shared", &[2])).unwrap();
        stored(&download, 2).await;
        apply(Action::SetPaused { paused: true }).unwrap();
        apply(Action::SetLimit { bytes: Some(16) }).unwrap();
        assert!(
            apply(add(key, &[3, 2, 4]))
                .unwrap_err()
                .contains("8 more bytes")
        );
        assert_eq!(download.tracks(&account, key).unwrap().len(), 2);
        apply(add(key, &[3, 2, 3])).unwrap();
        assert!(download.file(1).is_none() && download.file(2).is_some());
        assert_eq!(
            download.snapshot(&account).unwrap()["entries"][0]["state"],
            "waiting"
        );
        apply(Action::SetPaused { paused: false }).unwrap();
        stored(&download, 3).await;
        assert_eq!(
            download
                .tracks(&account, key)
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            [3, 2]
        );
        // Replace a track that is already being fetched. A late reply cannot restore it.
        apply(add(key, &[4, 2])).unwrap();
        tokio::time::timeout(Duration::from_secs(8), started.notified())
            .await
            .unwrap();
        apply(add(key, &[5, 2])).unwrap();
        release.notify_one();
        stored(&download, 5).await;
        assert!(download.file(4).is_none());
        assert_eq!(
            requests
                .lock()
                .unwrap()
                .iter()
                .filter(|id| **id == 2)
                .count(),
            1
        );
        assert_eq!(
            download.snapshot(&account).unwrap()["entries"][0]["state"],
            "done"
        );
        download.close();
        let reopened = open();
        assert_eq!(
            reopened
                .tracks(&account, key)
                .unwrap()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            [5, 2]
        );
        reopened.apply(&account, add(key, &[])).unwrap();
        assert!(reopened.file(2).is_some() && reopened.file(5).is_none());
        assert!(reopened.tracks(&account, key).unwrap().is_empty());
        reopened.close();
    }
}

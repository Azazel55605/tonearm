//! Durable, account-scoped offline audio. Only a complete, verified file is published.
//! A worker owns the transfer; the webview can sleep, reload or disconnect independently.
use crate::stream_cache::StreamCache;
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
use tonearm_client::{Client, Quality};

mod dynamic;
mod materials;
mod sync;
pub use dynamic::Policy;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub file_name: String,
    pub file_size: u64,
    #[serde(flatten)]
    pub metadata: serde_json::Map<String, Value>,
}
fn estimate(quality: Quality, ms: u64, start: u64, end: Option<u64>, file_size: u64) -> u64 {
    // MP3 has a small header and frame padding. Check the actual length before saving.
    match quality.kbps() {
        Some(rate) if ms > 0 && start == 0 && end.is_none() => {
            ms.saturating_mul(u64::from(rate)) / 8 + 4096
        }
        _ => file_size,
    }
}
impl Track {
    fn digest(&self) -> Option<&str> {
        self.metadata
            .get("fileDigest")?
            .as_str()
            .filter(|s| is_digest(s))
    }

    fn matches_source(&self, saved: &BTreeMap<i64, String>) -> bool {
        self.digest()
            .is_none_or(|d| saved.get(&self.id).is_some_and(|s| s == d))
    }

    fn projected(&self, quality: Quality) -> u64 {
        let value = |field: &str| self.metadata.get(field).and_then(Value::as_u64);
        estimate(
            quality,
            value("durationMs").unwrap_or_default(),
            value("startMs").unwrap_or_default(),
            value("endMs"),
            self.file_size,
        )
    }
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
    /// First unsaved track. Rebuilt on load and edits, advanced on completion.
    #[serde(skip)]
    cursor: usize,
    #[serde(default)]
    quality: Quality,
    #[serde(default)]
    revision: Option<String>,
    #[serde(flatten)]
    item: Item,
    tracks: Vec<Track>,
    state: Status,
    added_at: u64,
    error: Option<String>,
}
impl Entry {
    fn interrupted(&self) -> bool {
        self.state == Status::Failed && self.error.as_deref().is_some_and(transient)
    }
}
fn transient(error: &str) -> bool {
    error.starts_with("Can't reach the server") || error.starts_with("Incomplete audio file")
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
struct Settings {
    offline_mode: bool,
    stream_quality: Quality,
    mobile_quality: Quality,
    download_quality: Quality,
    cache_bytes: u64,
    prefetch: bool,
    wifi_only: bool,
    limit_bytes: Option<u64>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            offline_mode: false,
            stream_quality: Quality::Original,
            mobile_quality: Quality::Original,
            download_quality: Quality::Original,
            cache_bytes: 1_000_000_000,
            prefetch: true,
            wifi_only: true,
            limit_bytes: None,
        }
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
struct Catalog {
    #[serde(default)]
    dynamic: dynamic::Rotation,
    #[serde(default)]
    materials: BTreeMap<i64, materials::Pack>,
    #[serde(default)]
    moves_through: Option<(String, i64)>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pending_lyrics: BTreeSet<i64>,
    entries: Vec<Entry>,
    paused: bool,
    settings: Settings,
    #[serde(skip)]
    stored: BTreeMap<i64, u64>,
    #[serde(skip)]
    encoded: BTreeMap<i64, Quality>,
    /// What is actually on disk. A newer source may already be queued.
    #[serde(skip)]
    digests: BTreeMap<i64, String>,
}
impl Catalog {
    // A changed LRC leaves the audio digest untouched. Remember the work
    // across network failures and restart, also for automatic collections.
    fn queue_changed_lyrics(&mut self, old: &Self) {
        self.pending_lyrics
            .retain(|id| self.stored.contains_key(id));
        if self.stored.is_empty() {
            return;
        }
        let previous: BTreeMap<_, _> = old
            .entries
            .iter()
            .flat_map(|e| &e.tracks)
            .map(|t| (t.id, t))
            .collect();
        for t in self.entries.iter().flat_map(|e| &e.tracks) {
            if self.stored.contains_key(&t.id)
                && let Some(before) = previous.get(&t.id)
                && (before.metadata.get("lyricsRevision") != t.metadata.get("lyricsRevision")
                    || before.metadata.get("hasLyrics") != t.metadata.get("hasLyrics"))
            {
                self.pending_lyrics.insert(t.id);
            }
        }
    }

    fn add(&mut self, info: Item, mut tracks: Vec<Track>) -> Result<(), String> {
        if info.key.starts_with("dynamic:") {
            return Err("Reserved download key.".into());
        }
        let existing = self.entries.iter().position(|e| e.item.key == info.key);
        let quality = existing.map_or(self.settings.download_quality, |i| self.entries[i].quality);
        let mut seen = BTreeSet::new();
        tracks.retain(|t| seen.insert(t.id));
        if (existing.is_none()
            && tracks.is_empty()
            && !matches!(info.kind.as_str(), "favourites" | "mix"))
            || tracks
                .iter()
                .any(|t| t.id <= 0 || tonearm_core::is_provider_id(t.id) || t.file_size == 0)
        {
            return Err("No downloadable tracks in this item.".into());
        }
        let updates: BTreeMap<_, _> = tracks.iter().map(|t| (t.id, t)).collect();
        if let Some(limit) = self.settings.limit_bytes {
            let known = self.projection(None);
            let projected = self.projection(Some((&info.key, &tracks, quality)));
            let total =
                |sizes: &BTreeMap<i64, u64>| sizes.values().copied().fold(0, u64::saturating_add);
            let extra = self.material_bytes();
            let after = total(&projected).saturating_add(extra);
            let before = total(&known).saturating_add(extra);
            if after > limit && after > before {
                return Err(format!(
                    "Storage limit reached. This needs {} more bytes and {} bytes are available.",
                    after.saturating_sub(before),
                    limit.saturating_sub(before)
                ));
            }
        }
        self.invalidate_dynamic();
        // A shared track occupies one file even when several downloaded
        // collections reference it. Refresh metadata in every referencing row.
        for e in &mut self.entries {
            for old in &mut e.tracks {
                if let Some(new) = updates.get(&old.id) {
                    if new.digest().is_none()
                        && (old.file_size != new.file_size || old.file_name != new.file_name)
                    {
                        self.stored.remove(&old.id);
                        self.encoded.remove(&old.id);
                        self.digests.remove(&old.id);
                    }
                    if e.item.key != info.key {
                        old.clone_from(new);
                    }
                }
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
            entry.revision = None;
            entry.item = info;
            entry.tracks = tracks;
        } else {
            self.entries.push(Entry {
                cursor: 0,
                quality,
                revision: None,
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
    fn projection(&self, replacing: Option<(&str, &[Track], Quality)>) -> BTreeMap<i64, u64> {
        let mut sizes = BTreeMap::new();
        for entry in self.entries.iter().filter(|e| !e.automatic()) {
            if replacing.is_some_and(|(key, _, _)| entry.item.key == key) {
                continue;
            }
            for t in &entry.tracks {
                sizes
                    .entry(t.id)
                    .or_insert_with(|| self.bytes(t, entry.quality));
            }
        }
        if let Some((_, tracks, q)) = replacing {
            for t in tracks {
                sizes.entry(t.id).or_insert_with(|| self.bytes(t, q));
            }
        }
        sizes
    }
    fn bytes(&self, t: &Track, q: Quality) -> u64 {
        if !t.matches_source(&self.digests) {
            return t.projected(q);
        }
        self.stored
            .get(&t.id)
            .copied()
            .unwrap_or_else(|| t.projected(q))
    }
    fn quality(&self, id: i64) -> Quality {
        self.encoded.get(&id).copied().unwrap_or_default()
    }
    fn path(&self, dir: &Path, id: i64) -> PathBuf {
        audio_path(
            dir,
            id,
            self.quality(id),
            self.stored.get(&id).copied().unwrap_or_default(),
            self.digests.get(&id).map(String::as_str),
        )
    }
    fn record_file(&mut self, id: i64, size: u64, quality: Quality, digest: Option<&str>) {
        self.stored.insert(id, size);
        if quality == Quality::Original {
            self.encoded.remove(&id);
        } else {
            self.encoded.insert(id, quality);
        }
        if let Some(digest) = digest {
            self.digests.insert(id, digest.to_owned());
        } else {
            self.digests.remove(&id);
        }
    }
    fn playable(&self, t: &Track) -> Track {
        let mut t = t.clone();
        if let Some(rate) = self.quality(t.id).kbps() {
            t.file_size = self.stored[&t.id];
            t.metadata.insert("format".into(),json!({"codec":"MP3","sampleRate":48000,"bitDepth":null,"channels":2,"bitrateKbps":rate,"lossless":false}));
        }
        t
    }
    fn sizes(&self) -> BTreeMap<i64, u64> {
        self.entries
            .iter()
            .flat_map(|e| e.tracks.iter().map(|t| (t.id, t.file_size)))
            .collect()
    }
    fn reconcile(&mut self) {
        for e in &mut self.entries {
            e.cursor = 0;
        }
        self.advance();
    }
    // Completing a large folder should visit each track only once, including
    // tracks shared with a different collection that finished out of order.
    fn advance(&mut self) {
        for e in &mut self.entries {
            while e.tracks.get(e.cursor).is_some_and(|t| {
                self.stored.contains_key(&t.id) && e.current_file(t, &self.encoded, &self.digests)
            }) {
                e.cursor += 1;
            }
            if e.cursor == e.tracks.len() {
                e.state = Status::Done;
                e.error = None;
            } else if e.state == Status::Done {
                e.state = Status::Waiting;
            }
        }
    }
    fn next(&self) -> Option<(&str, &Track, Quality)> {
        if self.paused || self.settings.offline_mode {
            return None;
        }
        self.entries
            .iter()
            .filter(|e| e.state == Status::Waiting)
            .filter_map(|e| {
                e.tracks
                    .get(e.cursor)
                    .map(|t| (e.item.key.as_str(), t, e.quality))
            })
            .min_by_key(|(key, _, _)| key.starts_with("dynamic:"))
    }
}
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    SetDynamic {
        policy: Policy,
    },
    ClearDynamic,
    PinDynamic {
        id: i64,
    },
    SetAlbumMaterials {
        #[serde(rename = "albumId")]
        album_id: i64,
        value: bool,
    },
    Add {
        info: Item,
        tracks: Vec<Track>,
    },
    Pause {
        key: String,
    },
    Resume {
        key: String,
    },
    Retry {
        key: String,
    },
    Remove {
        key: String,
    },
    RemoveAll,
    SetPaused {
        paused: bool,
    },
    SetWifiOnly {
        value: bool,
    },
    SetLimit {
        bytes: Option<u64>,
    },
    SetOffline {
        value: bool,
    },
    SetCache {
        bytes: u64,
    },
    ClearCache,
    SetPrefetch {
        value: bool,
    },
    SetQuality {
        target: Target,
        quality: Quality,
    },
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Stream,
    Mobile,
    Download,
}

#[derive(Clone, Serialize)]
pub struct Progress {
    pub id: i64,
    pub bytes: u64,
}
pub type Notify = Arc<dyn Fn(&str, Option<Progress>) + Send + Sync>;
struct Active {
    sequence: u64,
    quality: Quality,
    key: String,
    progress: Progress,
    original_size: u64,
    digest: Option<String>,
}
#[derive(Default)]
struct RotationWork {
    waiting: Option<&'static str>,
    due: bool,
    refreshing: bool,
    error: Option<String>,
}
struct State {
    catalog: Catalog,
    active: Option<Active>,
    sequence: u64,
    running: bool,
    closed: bool,
    storage_error: Option<String>,
    waiting_wifi: bool,
    rotation: RotationWork,
    owner: Option<fs::File>,
    generation: u64,
    sync_error: Option<String>,
}
impl State {
    fn work(&self) -> bool {
        !self.closed
            && self.storage_error.is_none()
            && !self.catalog.paused
            && !self.catalog.settings.offline_mode
            && (self.rotation.due
                || self.catalog.next().is_some()
                || self.catalog.next_materials().is_some())
    }

    fn transferring(&self, sequence: u64) -> bool {
        !self.closed
            && self
                .active
                .as_ref()
                .is_some_and(|a| a.sequence == sequence && self.catalog.can_transfer(&a.key))
    }
}
pub struct Downloads {
    dir: PathBuf,
    account: String,
    client: Client,
    state: Mutex<State>,
    changed: Condvar,
    notify: Notify,
    pub cache: Arc<StreamCache>,
    sync_lock: Mutex<()>,
}
impl std::fmt::Debug for Downloads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Downloads").finish_non_exhaustive()
    }
}
fn is_digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

fn hex_digest(bytes: impl IntoIterator<Item = u8>) -> String {
    let mut hash = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(hash, "{byte:02x}");
    }
    hash
}

// Publish the source revision and verified length together with the bytes in
// one rename. A crash or failed replacement leaves the old file identifiable.
fn audio_path(dir: &Path, id: i64, quality: Quality, len: u64, digest: Option<&str>) -> PathBuf {
    dir.join(match (quality.kbps(), digest) {
        (Some(kbps), Some(hash)) => format!("{id}.{kbps}.{len}.{hash}.mp3"),
        (None, Some(hash)) => format!("{id}.{len}.{hash}.audio"),
        (Some(kbps), None) => format!("{id}.{kbps}.{len}.mp3"),
        (None, None) => format!("{id}.audio"),
    })
}
fn saved_file<'a>(
    path: &'a Path,
    sizes: &BTreeMap<i64, u64>,
) -> Option<(i64, u64, Quality, Option<&'a str>)> {
    let stem = path.file_stem()?.to_str()?;
    let (stem, digest) = stem
        .rsplit_once('.')
        .filter(|(_, s)| is_digest(s))
        .map_or((stem, None), |(prefix, hash)| (prefix, Some(hash)));
    let (id, sz, q) = if path.extension()? == "mp3" {
        let (id, rest) = stem.split_once('.')?;
        let (rate, len) = rest.split_once('.')?;
        let q: Quality = serde_json::from_value(json!(rate)).ok()?;
        q.kbps()?;
        (id.parse().ok()?, len.parse().ok()?, q)
    } else if digest.is_some() {
        let (id, len) = stem.split_once('.')?;
        (id.parse().ok()?, len.parse().ok()?, Quality::Original)
    } else {
        let id = stem.parse().ok()?;
        (id, *sizes.get(&id)?, Quality::Original)
    };
    (sizes.contains_key(&id)
        && sz > 0
        && fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == sz))
    .then_some((id, sz, q, digest))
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
    let extras = catalog.check_materials(dir);
    for file in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = file.map_err(|e| e.to_string())?.path();
        if path
            .extension()
            .is_some_and(|ext| ext == "audio" || ext == "mp3")
        {
            if let Some((id, size, q, digest)) = saved_file(&path, &sizes) {
                // A crash after publishing a new rendition but before deleting the
                // prior one may leave two complete files. Prefer the selected quality
                // regardless of the order in which the filesystem enumerates them.
                if catalog.stored.contains_key(&id) {
                    let (wanted, source) = catalog
                        .entries
                        .iter()
                        .find_map(|e| {
                            e.tracks
                                .iter()
                                .find(|t| t.id == id)
                                .map(|t| (e.quality, t.digest()))
                        })
                        .expect("saved file belongs to this catalogue");
                    let rank = |quality, version| {
                        (source.is_none() || version == source, quality == wanted)
                    };
                    if rank(q, digest)
                        <= rank(
                            catalog.quality(id),
                            catalog.digests.get(&id).map(String::as_str),
                        )
                    {
                        fs::remove_file(path).map_err(|e| e.to_string())?;
                        continue;
                    }
                    fs::remove_file(catalog.path(dir, id)).map_err(|e| e.to_string())?;
                }
                catalog.record_file(id, size, q, digest);
            } else {
                fs::remove_file(path).map_err(|e| e.to_string())?;
            }
        } else if path.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
            s.starts_with(".transfer-")
                || (s.starts_with("material-")
                    && path.extension().is_some_and(|ext| ext == "extra")
                    && !extras.contains(&path))
        }) {
            let _ = fs::remove_file(path);
        }
    }
    if catalog.has_previous() {
        catalog.trim_dynamic();
        let keep = catalog.sizes();
        for &id in catalog.stored.keys().filter(|id| !keep.contains_key(id)) {
            let _ = fs::remove_file(catalog.path(dir, id));
        }
        catalog.stored.retain(|id, _| keep.contains_key(id));
        catalog.encoded.retain(|id, _| keep.contains_key(id));
        catalog.digests.retain(|id, _| keep.contains_key(id));
    }
    catalog.reconcile();
    Ok(catalog)
}
impl Downloads {
    pub fn open(root: &Path, client: Client, username: &str, notify: Notify) -> Arc<Self> {
        let account = json!([client.base_url(), username]).to_string();
        let hash = hex_digest(Sha256::digest(account.as_bytes()));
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
        let catalog = result.unwrap_or_default();
        client.set_offline(catalog.settings.offline_mode);
        let cache = StreamCache::open(&dir, catalog.settings.cache_bytes, storage_error.is_none());
        let library = Arc::new(Self {
            cache,
            sync_lock: Mutex::new(()),
            dir,
            account,
            client,
            state: Mutex::new(State {
                rotation: RotationWork {
                    due: catalog.dynamic.policy.is_some(),
                    ..RotationWork::default()
                },
                catalog,
                generation: 0,
                sync_error: None,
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
        self.cache.close();
        s.active = None;
        s.owner.take();
        self.changed.notify_all();
    }
    pub fn streaming(&self) -> (Quality, bool) {
        let s = self.lock();
        let prefs = &s.catalog.settings;
        let wifi = wifi_available();
        let quality = if wifi {
            prefs.stream_quality
        } else {
            prefs.mobile_quality
        };
        (
            quality,
            wifi && prefs.prefetch && prefs.cache_bytes > 0 && !prefs.offline_mode && !s.closed,
        )
    }
    pub fn file(&self, id: i64) -> Option<PathBuf> {
        self.saved(id).map(|p| p.0)
    }
    pub fn saved(&self, id: i64) -> Option<(PathBuf, Quality)> {
        let s = self.lock();
        if s.closed {
            return None;
        }
        let size = s.catalog.stored.get(&id)?;
        let p = s.catalog.path(&self.dir, id);
        fs::metadata(&p)
            .is_ok_and(|m| m.len() == *size)
            .then_some((p, s.catalog.quality(id)))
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
            .map(|t| state.catalog.playable(t))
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
        let t = s.catalog.playable(t);
        let m = &t.metadata;
        let f = m.get("format")?;
        let path = if s.catalog.encoded.contains_key(&id) {
            Path::new("download.mp3")
        } else {
            Path::new(&t.file_name)
        };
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
    /// One bridge call for offline browsing, even for thousands of single
    /// downloads. Share one metadata row per file across all its collections.
    /// Avoid serializing every file's progress just to show collection names in the car.
    #[cfg(any(test, target_os = "android"))]
    pub fn car_entries(&self) -> Vec<(String, String, String, Option<i64>)> {
        let s = self.lock();
        s.catalog
            .entries
            .iter()
            .filter(|entry| {
                entry
                    .tracks
                    .iter()
                    .any(|t| s.catalog.stored.contains_key(&t.id))
            })
            .map(|entry| {
                let i = &entry.item;
                (
                    i.key.clone(),
                    i.title.clone(),
                    i.subtitle.clone(),
                    i.artwork_id,
                )
            })
            .collect()
    }

    pub fn saved_tracks(&self, key: Option<&str>) -> Result<Vec<Track>, String> {
        match key {
            Some(key) => self.tracks(&self.account, key),
            None => self.library(&self.account),
        }
    }

    pub fn library(&self, account: &str) -> Result<Vec<Track>, String> {
        let s = self.lock();
        self.validate(&s, account)?;
        let mut rows = BTreeMap::new();
        for track in s.catalog.entries.iter().flat_map(|e| &e.tracks) {
            if s.catalog.stored.contains_key(&track.id) {
                // Older downloads can lack folder metadata. Prefer the
                // complete copy regardless of which entry was saved first.
                let row = rows.entry(track.id).or_insert(track);
                if track.metadata.get("folder").is_some_and(Value::is_object) {
                    *row = track;
                }
            }
        }
        Ok(rows.into_values().map(|t| s.catalog.playable(t)).collect())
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
            .map(|t| s.catalog.playable(t))
            .collect())
    }

    pub fn snapshot(&self, account: &str) -> Result<Value, String> {
        let s = self.lock();
        self.validate(&s, account)?;
        let entries: Vec<_> = s.catalog.entries.iter().map(|entry| {
            let mut item = json!(entry.item);
            item["quality"] = json!(entry.quality);
            if let Some(source) = entry.item.key.strip_prefix("dynamic:") {
                item["dynamicSource"] = json!(source);
            }
            let tracks: Vec<_> = entry.tracks.iter().map(|track| {
                let current = entry.current_file(track, &s.catalog.encoded, &s.catalog.digests);
                json!({
                    "id": track.id,
                    "bytes": if current { s.catalog.bytes(track,entry.quality) } else { track.projected(entry.quality) },
                    "replacing": s.catalog.stored.contains_key(&track.id) && !current,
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
                let pending = entry.tracks.iter().filter(|t| !s.catalog.stored.contains_key(&t.id)
                    || !entry.current_file(t, &s.catalog.encoded, &s.catalog.digests)).count();
                json!({"tracks": pending, "reason": reason})
            });
            item
        }).collect();
        Ok(
            json!({"generation":s.generation,"syncError":s.sync_error,"cacheUsed":self.cache.used(),"entries":entries,"stored":s.catalog.stored,"partial":s.active.as_ref().map(|a|&a.progress),"paused":s.catalog.paused,"settings":s.catalog.settings,"waitingWifi":s.waiting_wifi,"materials":s.catalog.material_state(), "dynamic":self.dynamic_state(&s)}),
        )
    }

    pub fn apply(self: &Arc<Self>, account: &str, action: Action) -> Result<(), String> {
        let mut s = self.lock();
        self.validate(&s, account)?;
        let mut next = s.catalog.clone();
        let pausing = matches!(action, Action::Pause { .. });
        let clear_cache = matches!(action, Action::ClearCache);
        match action {
            Action::SetDynamic { policy } => next.configure_dynamic(Some(policy))?,
            Action::ClearDynamic => next.configure_dynamic(None)?,
            Action::PinDynamic { id } => next.pin_dynamic(id)?,
            Action::SetAlbumMaterials { album_id, value } => {
                next.request_materials(album_id, value)?;
                next.invalidate_dynamic();
            }
            Action::Add { info, tracks } => next.add(info, tracks)?,
            Action::Remove { key } => next.remove_download(&key),
            Action::RemoveAll => {
                next.entries.clear();
                next.configure_dynamic(None)?;
            }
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
            Action::SetLimit { bytes } => {
                next.settings.limit_bytes = bytes;
                next.invalidate_dynamic();
            }
            Action::SetOffline { value } => next.settings.offline_mode = value,
            Action::SetCache { bytes } => next.settings.cache_bytes = bytes,
            Action::ClearCache => {}
            Action::SetPrefetch { value } => next.settings.prefetch = value,
            Action::SetQuality { target, quality } => match target {
                Target::Stream => next.settings.stream_quality = quality,
                Target::Mobile => next.settings.mobile_quality = quality,
                Target::Download => next.settings.download_quality = quality,
            },
        }
        self.commit(&mut s, next, clear_cache)?;
        if s.catalog.dynamic.policy.is_none() || s.rotation.due {
            s.rotation.error = None;
        }
        s.sync_error = None;
        drop(s);
        (self.notify)(&self.account, None);
        self.wake();
        Ok(())
    }
    fn commit(&self, s: &mut State, mut next: Catalog, clear_cache: bool) -> Result<(), String> {
        next.trim_dynamic();
        let needed = next.sizes();
        next.stored.retain(|id, _| needed.contains_key(id));
        next.encoded.retain(|id, _| needed.contains_key(id));
        next.digests.retain(|id, _| needed.contains_key(id));
        if !next.materials.is_empty() {
            let albums: BTreeSet<_> = next
                .entries
                .iter()
                .flat_map(|e| &e.tracks)
                .filter_map(Track::album_id)
                .collect();
            next.materials.retain(|album, _| albums.contains(album));
        }
        next.reconcile();
        next.queue_changed_lyrics(&s.catalog);
        crate::save_json(&self.dir.join("catalog.json"), &next)?;
        self.client.set_offline(next.settings.offline_mode);
        self.cache.configure(next.settings.cache_bytes, clear_cache);
        s.generation += 1;
        s.rotation.due = next.dynamic.policy.is_some() && next.dynamic.stamp.is_none();
        if let Some(active) = &s.active
            && (!next.can_transfer(&active.key)
                || !next.entries.iter().any(|e| {
                    e.item.key == active.key
                        && e.quality == active.quality
                        && e.state == Status::Waiting
                        && e.tracks.iter().any(|t| {
                            t.id == active.progress.id
                                && t.file_size == active.original_size
                                && t.digest() == active.digest.as_deref()
                        })
                }))
        {
            s.active = None;
        }
        let old = std::mem::replace(&mut s.catalog, next);
        s.catalog.clean_materials(&old, &self.dir);
        for id in old
            .stored
            .keys()
            .filter(|id| !s.catalog.stored.contains_key(id))
        {
            let _ = fs::remove_file(old.path(&self.dir, *id));
            let _ = fs::remove_file(self.dir.join(format!("lyrics-{id}.json")));
            let _ = fs::remove_file(self.dir.join(format!("fade-{id}.json")));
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
        Ok(())
    }
    fn wake(self: &Arc<Self>) {
        let mut s = self.lock();
        self.changed.notify_all();
        if s.running || !s.work() {
            return;
        }
        s.running = true;
        let this = self.clone();
        std::thread::spawn(move || this.run());
    }
    fn run(self: &Arc<Self>) {
        let mut service = None;
        loop {
            let mut s = self.lock();
            if !s.work() {
                s.running = false;
                s.waiting_wifi = false;
                s.rotation.waiting = None;
                return;
            }
            let waiting_wifi = s.catalog.settings.wifi_only && !wifi_available();
            let manual = s
                .catalog
                .next()
                .is_some_and(|(key, _, _)| !key.starts_with("dynamic:"));
            let extras = if manual {
                None
            } else {
                s.catalog.next_materials()
            };
            let waiting_dynamic = if manual || extras.is_some() {
                None
            } else {
                s.catalog.blocked_dynamic()
            };
            if waiting_wifi || !allowed() || waiting_dynamic.is_some() {
                service.take();
                if s.waiting_wifi != waiting_wifi || s.rotation.waiting != waiting_dynamic {
                    s.waiting_wifi = waiting_wifi;
                    s.rotation.waiting = waiting_dynamic;
                    (self.notify)(&self.account, None);
                }
                drop(
                    self.changed
                        .wait_timeout(s, Duration::from_secs(2))
                        .unwrap_or_else(PoisonError::into_inner),
                );
                continue;
            }
            s.rotation.waiting = None;
            s.waiting_wifi = false;
            if let Some(album) = extras {
                let generation = s.generation;
                drop(s);
                service.get_or_insert_with(TransferGuard::start);
                self.transfer_materials(album, generation);
                continue;
            }
            if !manual && s.rotation.due {
                drop(s);
                service.get_or_insert_with(TransferGuard::start);
                self.plan_when_ready();
                continue;
            }
            let Some((key, track, quality)) = s.catalog.next() else {
                continue;
            };
            let key = key.to_owned();
            let track = track.clone();
            s.waiting_wifi = false;
            s.sequence += 1;
            let sequence = s.sequence;
            s.active = Some(Active {
                sequence,
                quality,
                original_size: track.file_size,
                digest: track.digest().map(str::to_owned),
                key: key.clone(),
                progress: Progress {
                    id: track.id,
                    bytes: 0,
                },
            });
            drop(s);
            (self.notify)(&self.account, None);
            service.get_or_insert_with(TransferGuard::start);
            if self.adopt_original(&track, quality, sequence) {
                continue;
            }
            let result = self.retry_transfer(&track, quality, sequence);
            self.finish_transfer(&track, &key, quality, sequence, result);
        }
    }

    // On the first sync after an upgrade, verify a legacy original locally
    // instead of downloading the whole library. Never hash under the mutex.
    fn adopt_original(&self, track: &Track, quality: Quality, sequence: u64) -> bool {
        let Some(expected) = track.digest() else {
            return false;
        };
        let old = {
            let s = self.lock();
            if quality != Quality::Original
                || s.catalog.quality(track.id) != Quality::Original
                || s.catalog.digests.contains_key(&track.id)
                || s.catalog.stored.get(&track.id) != Some(&track.file_size)
            {
                return false;
            }
            s.catalog.path(&self.dir, track.id)
        };
        let Ok(mut file) = fs::File::open(&old) else {
            return false;
        };
        let mut sha = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        loop {
            if !self.lock().transferring(sequence) {
                return false;
            }
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => sha.update(&buf[..n]),
                Err(_) => return false,
            }
        }
        drop(file);
        if hex_digest(sha.finalize()) != expected {
            return false;
        }
        let mut s = self.lock();
        let dest = audio_path(
            &self.dir,
            track.id,
            quality,
            track.file_size,
            Some(expected),
        );
        if !s.transferring(sequence) || fs::rename(old, dest).is_err() {
            return false;
        }
        s.catalog
            .record_file(track.id, track.file_size, quality, Some(expected));
        s.active = None;
        s.catalog.advance();
        drop(s);
        (self.notify)(&self.account, None);
        true
    }

    fn finish_transfer(
        &self,
        track: &Track,
        key: &str,
        quality: Quality,
        sequence: u64,
        result: Result<Option<(tempfile::NamedTempFile, u64)>, String>,
    ) {
        let mut s = self.lock();
        if s.active.as_ref().is_none_or(|a| a.sequence != sequence) {
            return;
        }
        s.active = None;
        let automatic = key.starts_with("dynamic:");
        let stored = match result {
            _ if !s.catalog.can_transfer(key) => Ok(None),
            Ok(Some((_, len))) if automatic && !s.catalog.dynamic_fits(track.id, len) => Err(
                "Dynamic download budget reached. Increase the budget or choose a smaller quality."
                    .into(),
            ),
            Ok(Some((_, len)))
                if !automatic
                    && s.catalog.settings.limit_bytes.is_some_and(|limit| {
                        s.catalog
                            .stored
                            .values()
                            .sum::<u64>()
                            .saturating_sub(
                                s.catalog.stored.get(&track.id).copied().unwrap_or_default(),
                            )
                            .saturating_add(s.catalog.material_bytes())
                            .saturating_add(len)
                            > limit
                    }) =>
            {
                Err("Storage limit reached. Increase the download limit and try again.".into())
            }
            Ok(Some((file, len))) => file
                .persist(audio_path(
                    &self.dir,
                    track.id,
                    quality,
                    len,
                    track.digest(),
                ))
                .map(|_| Some(len))
                .map_err(|e| e.to_string()),
            Ok(None) => Ok(None),
            Err(e) => Err(e),
        };
        let complete = matches!(stored, Ok(Some(_)));
        match stored {
            Ok(Some(len)) => {
                if s.catalog.stored.contains_key(&track.id)
                    && !track.matches_source(&s.catalog.digests)
                {
                    for kind in ["lyrics", "fade"] {
                        let _ = fs::remove_file(self.dir.join(format!("{kind}-{}.json", track.id)));
                    }
                }
                if automatic
                    && (s.catalog.stored.contains_key(&track.id) || s.catalog.has_previous())
                {
                    if let Err(e) = self.replace_dynamic(&mut s, track, quality, len) {
                        s.storage_error = Some(e);
                    }
                } else {
                    let old = s
                        .catalog
                        .stored
                        .contains_key(&track.id)
                        .then(|| s.catalog.path(&self.dir, track.id));
                    s.catalog
                        .record_file(track.id, len, quality, track.digest());
                    s.catalog.advance();
                    if let Some(path) = old
                        && path != s.catalog.path(&self.dir, track.id)
                    {
                        let _ = fs::remove_file(path);
                    }
                }
            }
            Ok(None) => {}
            Err(error) => {
                if let Some(e) = s.catalog.entries.iter_mut().find(|e| e.item.key == key) {
                    e.error = Some(error);
                    e.state = Status::Failed;
                }
            }
        }
        if !complete && let Err(e) = crate::save_json(&self.dir.join("catalog.json"), &s.catalog) {
            s.storage_error = Some(e);
        }
        drop(s);
        (self.notify)(&self.account, None);
        if complete {
            self.save_extras(track);
        }
    }
    fn retry_transfer(
        &self,
        track: &Track,
        quality: Quality,
        seq: u64,
    ) -> Result<Option<(tempfile::NamedTempFile, u64)>, String> {
        // A brief outage (e.g. moving to another access point) does not
        // invalidate the collection. Never concatenate unverified partial files.
        for delay in [0, 1, 3, 7] {
            let active = |s: &State| s.transferring(seq);
            let (s, _) = self
                .changed
                .wait_timeout_while(self.lock(), Duration::from_secs(delay), |state| {
                    active(state)
                })
                .unwrap_or_else(PoisonError::into_inner);
            if !active(&s) {
                return Ok(None);
            }
            drop(s);
            match self.transfer(track, quality, seq) {
                Err(e) if delay < 7 && transient(&e) => {}
                result => return result,
            }
        }
        unreachable!()
    }
    fn transfer(
        &self,
        track: &Track,
        quality: Quality,
        sequence: u64,
    ) -> Result<Option<(tempfile::NamedTempFile, u64)>, String> {
        let mut file = tempfile::Builder::new()
            .prefix(".transfer-")
            .tempfile_in(&self.dir)
            .map_err(|e| e.to_string())?;
        let audio = self
            .client
            .audio(track.id, quality)
            .map_err(|e| e.to_string())?;
        let expected = audio.length.unwrap_or(track.file_size);
        if self
            .lock()
            .active
            .as_ref()
            .is_some_and(|a| a.key.starts_with("dynamic:"))
        {
            self.check_space(expected)?;
        }
        if expected == 0 || (quality == Quality::Original && expected != track.file_size) {
            return Err("File size changed. Sync downloads and try again.".into());
        }
        let mut reader = audio.reader;
        let mut verify =
            (quality == Quality::Original && track.digest().is_some()).then(Sha256::new);
        let mut bytes = 0u64;
        let mut buf = vec![0; 128 * 1024];
        let mut last = Instant::now();
        loop {
            let mut s = self.lock();
            if !s.transferring(sequence) {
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
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Can't reach the server: {e}"))?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > expected {
                return Err("The server returned more audio than expected.".into());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Cannot save audio: {e}"))?;
            if let Some(hash) = &mut verify {
                hash.update(&buf[..n]);
            }
        }
        if bytes != expected {
            return Err(format!(
                "Incomplete audio file ({bytes} of {expected} bytes)."
            ));
        }
        if let Some(hash) = verify
            && Some(hex_digest(hash.finalize()).as_str()) != track.digest()
        {
            return Err("File contents changed. Sync downloads and try again.".into());
        }
        file.as_file().sync_all().map_err(|e| e.to_string())?;
        Ok(Some((file, bytes)))
    }
    fn can_save_extra(state: &State, id: i64) -> bool {
        !state.closed
            && allowed()
            && !state.catalog.settings.offline_mode
            && state.catalog.stored.contains_key(&id)
            && (!state.catalog.settings.wifi_only || wifi_available())
            && (state.catalog.dynamic.policy.is_none()
                || state.catalog.blocked_dynamic().is_none()
                || !state.catalog.automatic_tracks().any(|t| t.id == id))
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
            self.write_lyrics(&self.lock(), t.id, Some(&lyrics));
        }
    }

    pub(super) fn cache_lyrics(&self, id: i64, lyrics: &Value) {
        let s = self.lock();
        // Keep the previous pair together if the replacement audio has
        // not finished downloading yet.
        if s.catalog.stored.contains_key(&id)
            && s.catalog
                .entries
                .iter()
                .flat_map(|e| &e.tracks)
                .any(|t| t.id == id && t.matches_source(&s.catalog.digests))
        {
            self.write_lyrics(&s, id, Some(lyrics));
        }
    }

    fn write_lyrics(&self, s: &State, id: i64, lyrics: Option<&Value>) -> bool {
        if !Self::can_save_extra(s, id) {
            return false;
        }
        let path = self.dir.join(format!("lyrics-{id}.json"));
        match lyrics {
            Some(data) => crate::save_json(&path, data).is_ok(),
            None => match fs::remove_file(path) {
                Ok(()) => true,
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            },
        }
    }
    pub fn cover(&self, id: i64) -> Option<Vec<u8>> {
        fs::read(self.dir.join(format!("cover-{id}.jpg"))).ok()
    }
    pub fn lyrics(&self, id: i64) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.dir.join(format!("lyrics-{id}.json"))).ok()?).ok()
    }

    pub fn analysis(&self, id: i64) -> Option<Value> {
        let t = self.metadata(id)?.metadata;
        let start = t.get("startMs").and_then(Value::as_u64).unwrap_or_default();
        let end = t.get("endMs").and_then(Value::as_u64);
        let levels = t.get("loudness");
        let fade = self.smart_fade(id, None, start, end, None);
        Some(crate::sound::analysis_view(
            fade.as_ref(),
            levels.and_then(|v| v["trackLufs"].as_f64()),
            levels.and_then(|v| v["trackPeakDb"].as_f64()),
        ))
    }

    /// Analyse the saved copy, including downloads predating smart fades.
    /// The sidecar follows the account-scoped file and its CUE range.
    /// With no worker callback, only return cached results.
    pub fn smart_fade(
        &self,
        id: i64,
        extension: Option<&str>,
        start_ms: u64,
        end_ms: Option<u64>,
        active: Option<&dyn Fn() -> bool>,
    ) -> Option<tonearm_core::smart_fade::Analysis> {
        let (path, quality) = self.saved(id)?;
        let meta = fs::metadata(&path).ok()?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|v| v.duration_since(UNIX_EPOCH).ok());
        let key = json!([quality, meta.len(), modified, start_ms, end_ms]);
        let cache = self.dir.join(format!("fade-{id}.json"));
        if modified.is_some()
            && let Ok(data) = fs::read(&cache)
            && let Ok((saved_key, analysis)) = serde_json::from_slice::<(Value, _)>(&data)
            && saved_key == key
        {
            return Some(analysis);
        }
        let active = active?;
        if !active() {
            return None;
        }
        let file = fs::File::open(&path).ok()?;
        let hint = if quality == Quality::Original {
            extension
        } else {
            Some("mp3")
        };
        let mut decoder = tonearm_engine::Decoder::open(Box::new(file), hint).ok()?;
        let analysis =
            tonearm_engine::decode::smart_fade::analyse(&mut decoder, start_ms, end_ms, active)?;
        if modified.is_some() && self.file(id).as_ref() == Some(&path) {
            let _ = crate::save_json(&cache, &(key, &analysis));
        }
        Some(analysis)
    }
}
// Keep one foreground grant across consecutive tracks and extras. Drop it
// while waiting for Wi-Fi or when the queue drains, even on an early return.
struct TransferGuard;
impl TransferGuard {
    fn start() -> Self {
        #[cfg(target_os = "android")]
        crate::android::download_active(true);
        Self
    }
}
impl Drop for TransferGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        crate::android::download_active(false);
    }
}
fn allowed() -> bool {
    #[cfg(target_os = "android")]
    {
        crate::android::download_allowed()
    }
    #[cfg(not(target_os = "android"))]
    {
        true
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

    pub(super) fn add(key: &str, ids: &[i64]) -> Action {
        serde_json::from_value(json!({
            "kind":"add", "info":{"key":key,"kind":key.split(':').next().unwrap(),"title":key,"subtitle":"","artworkId":null,"seed":key},
            "tracks":ids.iter().map(|id|json!({"id":id,"fileName":"song.flac","fileSize":8})).collect::<Vec<_>>(),
        })).unwrap()
    }

    pub(super) async fn stored(d: &Downloads, id: i64) {
        tokio::time::timeout(Duration::from_secs(8), async {
            while d.file(id).is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sync_resumes_interrupted_tracks_but_respects_pause_and_storage_errors() {
        let dir = tempfile::tempdir().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let account = json!([address, "listener"]).to_string();
        tokio::spawn(async move {
            let app = Router::new().route(
                "/api/v1/library/changes",
                get(|| async {
                    axum::Json(json!({"instance":"test","revision":1,"scanning":false,
                    "favourites":0,"playlists":0,"mixes":0,"day":1}))
                }),
            );
            axum::serve(listener, app).await.unwrap();
        });
        let library = Downloads::open(
            dir.path(),
            Client::new(&address).unwrap(),
            "listener",
            Arc::new(|_, _| {}),
        );
        let mut s = library.lock();
        for id in 1..=4 {
            let Action::Add { info, tracks } = add(&format!("track:{id}"), &[id]) else {
                unreachable!()
            };
            s.catalog.add(info, tracks).unwrap();
        }
        for (e, reason) in s.catalog.entries.iter_mut().zip([
            "Can't reach the server: connection lost",
            "Incomplete audio file (3 of 8 bytes).",
            "Storage limit reached.",
            "Can't reach the server",
        ]) {
            e.state = Status::Failed;
            e.error = Some(reason.into());
        }
        s.catalog.entries[3].state = Status::Paused;
        // Inspect the queue before the worker gets a chance to take it.
        s.running = true;
        drop(s);
        library.sync(&account, false).unwrap();
        let mut s = library.lock();
        assert_eq!(
            s.catalog
                .entries
                .iter()
                .map(|e| e.state)
                .collect::<Vec<_>>(),
            [
                Status::Waiting,
                Status::Waiting,
                Status::Failed,
                Status::Paused
            ]
        );
        assert_eq!(s.catalog.next().unwrap().1.id, 1);
        s.catalog.stored.insert(1, 8);
        s.catalog.advance();
        assert_eq!(s.catalog.next().unwrap().1.id, 2);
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

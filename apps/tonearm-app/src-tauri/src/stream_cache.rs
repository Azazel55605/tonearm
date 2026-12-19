//! Evictable per-account audio. Downloads are siblings of this directory and
//! never participate in its budget. Only whole, versioned files can be hits.
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};
use tempfile::NamedTempFile;
use tonearm_client::{Client, Observe, Quality};

type Key = (i64, Quality);

struct Hit {
    key: Key,
    version: String,
    len: u64,
    path: PathBuf,
}

impl Hit {
    fn load(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.strip_suffix(".cache")?;
        let mut parts = name.split('.');
        let id = parts.next()?.parse().ok()?;
        let quality =
            serde_json::from_value(serde_json::Value::String(parts.next()?.into())).ok()?;
        let len = parts.next()?.parse().ok()?;
        let version = parts.next()?;
        if parts.next().is_some()
            || version.len() != 64
            || len == 0
            || fs::metadata(path).ok()?.len() != len
        {
            return None;
        }
        Some(Self {
            key: (id, quality),
            version: version.into(),
            len,
            path: path.into(),
        })
    }
}

#[derive(Default)]
struct Index {
    limit: u64,
    files: VecDeque<Hit>,
    pending: BTreeMap<Key, u64>,
    generation: u64,
    closed: bool,
}
impl Index {
    fn used(&self) -> u64 {
        self.files.iter().map(|f| f.len).sum()
    }
    fn trim(&mut self, extra: u64) -> bool {
        let reserved = self.pending.values().sum::<u64>().saturating_add(extra);
        if reserved > self.limit {
            return false;
        }
        let mut total = self.used();
        while total > self.limit - reserved {
            let Some(hit) = self.files.pop_front() else {
                return false;
            };
            let _ = fs::remove_file(hit.path);
            total -= hit.len;
        }
        true
    }
}

pub struct StreamCache {
    dir: PathBuf,
    index: Mutex<Index>,
}
impl StreamCache {
    pub fn open(dir: &Path, limit: u64, writable: bool) -> Arc<Self> {
        let dir = dir.join("streams");
        let mut index = Index {
            limit,
            closed: !writable,
            ..Index::default()
        };
        if writable
            && fs::create_dir_all(&dir).is_ok()
            && let Ok(entries) = fs::read_dir(&dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(hit) = Hit::load(&path) {
                    index.files.push_back(hit);
                } else if path.extension().is_some_and(|ext| ext == "cache")
                    || entry.file_name().to_string_lossy().starts_with(".partial-")
                {
                    let _ = fs::remove_file(path);
                }
            }
            index
                .files
                .make_contiguous()
                .sort_by_cached_key(|f| fs::metadata(&f.path).and_then(|m| m.modified()).ok());
            index.trim(0);
        }
        Arc::new(Self {
            dir,
            index: Mutex::new(index),
        })
    }
    fn lock(&self) -> MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn used(&self) -> u64 {
        self.lock().used()
    }
    pub fn configure(&self, limit: u64, clear: bool) {
        let mut i = self.lock();
        if limit == i.limit && !clear {
            return;
        }
        i.generation += 1;
        i.pending.clear();
        i.limit = if clear { 0 } else { limit };
        i.trim(0);
        i.limit = limit;
    }
    pub fn close(&self) {
        self.lock().closed = true;
    }

    pub fn file(&self, client: &Client, id: i64, q: Quality) -> Option<File> {
        let key = (id, q);
        if !self.lock().files.iter().any(|f| f.key == key) {
            return None;
        }
        // Recheck authorisation and source identity, even after a restart.
        let version = client.audio_version(id).ok()??;
        let mut i = self.lock();
        let pos = i.files.iter().position(|f| f.key == key)?;
        let hit = i.files.remove(pos)?;
        if hit.version == version
            && !i.closed
            && let Ok(f) = File::open(&hit.path)
            && f.metadata().is_ok_and(|m| m.len() == hit.len)
        {
            let _ = f.set_modified(SystemTime::now());
            i.files.push_back(hit);
            return Some(f);
        }
        let _ = fs::remove_file(hit.path);
        None
    }

    fn begin(self: &Arc<Self>, key: Key, version: &str, len: u64) -> Option<Writer> {
        let mut i = self.lock();
        if i.closed
            || len == 0
            || len > i.limit
            || i.pending.contains_key(&key)
            || i.files.iter().any(|f| f.key == key)
            || !i.trim(len)
        {
            return None;
        }
        let file = tempfile::Builder::new()
            .prefix(".partial-")
            .tempfile_in(&self.dir)
            .ok()?;
        let quality = key
            .1
            .kbps()
            .map_or_else(|| "original".to_owned(), |v| v.to_string());
        let path = self
            .dir
            .join(format!("{}.{quality}.{len}.{version}.cache", key.0));
        i.pending.insert(key, len);
        Some(Writer {
            cache: self.clone(),
            generation: i.generation,
            hit: Some(Hit {
                key,
                version: version.into(),
                len,
                path,
            }),
            file: Some(file),
            written: 0,
        })
    }

    /// The range reader does the fetching. A seek that leaves a gap abandons
    /// this copy, without blocking or failing the actual playback.
    pub fn observe(
        self: &Arc<Self>,
        id: i64,
        q: Quality,
        version: &str,
        len: u64,
    ) -> Option<Observe> {
        let pending = Mutex::new(Some(self.begin((id, q), version, len)?));
        Some(Arc::new(move |offset, bytes| {
            let mut slot = pending.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(writer) = slot.as_mut()
                && (writer.written != offset || !writer.append(bytes))
            {
                slot.take();
            }
        }))
    }

    pub fn prefetch(
        self: &Arc<Self>,
        client: &Client,
        id: i64,
        q: Quality,
        active: &dyn Fn() -> bool,
    ) {
        {
            let i = self.lock();
            if i.closed
                || i.limit == 0
                || i.pending.contains_key(&(id, q))
                || i.files.iter().any(|h| h.key == (id, q))
            {
                return;
            }
        }
        if !active() {
            return;
        }
        let Ok(mut audio) = client.audio(id, q) else {
            return;
        };
        let (Some(version), Some(len)) = (audio.version, audio.length) else {
            return;
        };
        let Some(mut writer) = self.begin((id, q), &version, len) else {
            return;
        };
        let mut buf = vec![0; 128 * 1024];
        while active() {
            let Ok(n) = audio.reader.read(&mut buf) else {
                break;
            };
            if n == 0 || !writer.append(&buf[..n]) {
                break;
            }
        }
    }
}

struct Writer {
    cache: Arc<StreamCache>,
    generation: u64,
    hit: Option<Hit>,
    file: Option<NamedTempFile>,
    written: u64,
}
impl Writer {
    /// Returns true only while more bytes are needed.
    fn append(&mut self, bytes: &[u8]) -> bool {
        let Some(hit) = &self.hit else {
            return false;
        };
        {
            let i = self.cache.lock();
            if i.closed || self.generation != i.generation {
                return false;
            }
        }
        self.written += bytes.len() as u64;
        if self.written > hit.len
            || self
                .file
                .as_mut()
                .is_none_or(|f| f.write_all(bytes).is_err())
        {
            return false;
        }
        if self.written < hit.len {
            return true;
        }
        let mut i = self.cache.lock();
        if !i.closed
            && self.generation == i.generation
            && let Some(file) = self.file.take()
            && let Some(hit) = self.hit.take()
        {
            i.pending.remove(&hit.key);
            if file.persist(&hit.path).is_ok() {
                i.files.push_back(hit);
            }
        }
        false
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        if let Some(hit) = &self.hit {
            let mut i = self.cache.lock();
            if self.generation == i.generation {
                i.pending.remove(&hit.key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_entries_survive_and_explicit_audio_is_untouched() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("1.audio");
        fs::write(&original, b"original").unwrap();
        let q = Quality::Original;
        let cache = StreamCache::open(root.path(), 8, true);
        let tag = "a".repeat(64);
        let partial = cache.observe(1, q, &tag, 8).unwrap();
        partial(0, b"xx");
        partial(4, b"xxxx");
        assert_eq!(cache.used(), 0);
        for id in 1..=3 {
            cache.observe(id, q, &tag, 4).unwrap()(0, b"data");
        }
        assert_eq!(cache.used(), 8);
        assert_eq!(cache.lock().files.front().unwrap().key, (2, q));
        let cache = StreamCache::open(root.path(), 8, true);
        assert_eq!(cache.used(), 8);
        let late = cache.observe(4, q, &tag, 4).unwrap();
        cache.configure(8, true);
        late(0, b"late");
        assert_eq!(cache.used(), 0);
        assert_eq!(fs::read(original).unwrap(), b"original");
    }
}

//! The connection to a Tonearm server: sign-in, saved session, API reads,
//! artwork, and streams for the engine.
//!
//! The session token stays on the Rust side and is saved in the app's config
//! folder (`server.json`), so the web UI never handles it.

use crate::downloads::{Downloads, Notify};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use serde::{Deserialize, Serialize};
use tonearm_client::{Client, RangeReader, User};
use tonearm_engine::{StreamOpener, StreamReader};

/// What the UI shows about the connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub url: String,
    pub username: String,
    pub role: String,
    #[serde(default)]
    pub offline_mode: bool,
    /// False when HTTPS certificates aren't checked (self-signed servers).
    pub check_certificate: bool,
}

/// Saved between runs.
#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    url: String,
    token: String,
    user: User,
    #[serde(default = "yes")]
    check_certificate: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone)]
struct Connection {
    offline: Arc<AtomicBool>,
    // Per login. Serialize reports separately from the connection and player
    // locks so a final stop cannot overtake a pending heartbeat.
    reported: Arc<std::sync::Mutex<Option<i64>>>,
    downloads: Arc<Downloads>,
    client: Client,
    user: User,
}

impl Connection {
    fn info(&self) -> ServerInfo {
        ServerInfo {
            url: self.client.base_url().to_owned(),
            username: self.user.username.clone(),
            role: self.user.role.clone(),
            offline_mode: self.client.offline(),
            check_certificate: self.client.checks_certificate(),
        }
    }
}

/// The current connection, if any.
pub struct Server {
    trace: RwLock<tonearm_core::diagnostics::Trace>,
    downloads_dir: PathBuf,
    notify: Notify,
    file: PathBuf,
    conn: RwLock<Option<Connection>>,
}

// App calls only manage the signed-in listener. The native recorder owns
// device uploads and Discogs credentials are managed in the admin UI.
fn integration_request(body: Option<&serde_json::Value>) -> bool {
    matches!(
        body.and_then(|v| v.get("type"))
            .and_then(serde_json::Value::as_str),
        Some(
            "status"
                | "listenBrainzLink"
                | "listenBrainzSharing"
                | "listenBrainzRetry"
                | "listenBrainzUnlink"
                | "listenBrainzDiscover"
                | "podcastAdd"
                | "podcastReplace"
                | "podcastRefresh"
                | "podcastRemove"
                | "discogsRelease"
        )
    )
}

// Guest browsers use separate, limited credentials directly against the
// server. Keep the saved login scoped to host and membership requests.
fn sharing_request(method: &str, path: &str) -> bool {
    let segments = path.split('/').collect::<Vec<_>>();
    let playlist = |id: &str| id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit());
    if let ["jukebox", rest @ ..] = segments.as_slice() {
        return match (method, rest) {
            ("GET" | "POST", ["cards" | "pairings"]) | ("POST", ["print"]) => true,
            ("GET" | "PUT" | "DELETE", ["cards", id])
            | ("POST", ["cards", id, "play"])
            | ("DELETE" | "PUT", ["pairings", id]) => playlist(id),
            _ => false,
        };
    }
    match (method, segments.as_slice()) {
        ("GET" | "POST", ["broadcasts" | "rooms"]) => true,
        ("GET" | "PUT", ["playlists", id, "members"])
        | ("GET" | "PUT" | "DELETE", ["broadcasts", id])
        | ("GET", ["broadcasts", id, "live"])
        | ("PUT", ["broadcasts", id, "members"])
        | ("POST", ["broadcasts", id, "requests"]) => playlist(id),
        ("DELETE", ["broadcasts" | "playlists", id, "members", user]) => {
            playlist(id)
                && user.bytes().all(|c| c.is_ascii_digit())
                && user.parse::<i64>().is_ok_and(|n| n > 0)
        }
        ("GET" | "POST" | "DELETE", ["rooms", id]) => id.strip_prefix("room_").is_some_and(|key| {
            key.len() == 43
                && key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        }),
        _ => false,
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(c) = self
            .conn
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            c.downloads.close();
        }
    }
}

fn host_of(url: &str) -> &str {
    url.split("://").nth(1).unwrap_or(url)
}

impl Server {
    /// Loads a saved session from `config_dir`, if there is one.
    #[cfg(test)]
    pub fn load(config_dir: &Path) -> Self {
        Self::with_downloads(
            config_dir,
            config_dir.join("downloads"),
            Arc::new(|_, _| {}),
        )
    }
    pub fn with_downloads(config_dir: &Path, downloads_dir: PathBuf, notify: Notify) -> Self {
        let file = config_dir.join("server.json");
        let conn = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
            .and_then(|s| {
                let client = Client::with_options(&s.url, s.check_certificate)
                    .ok()?
                    .with_token(s.token);
                Some(Connection {
                    offline: Arc::default(),
                    reported: Arc::default(),
                    downloads: Downloads::open(
                        &downloads_dir,
                        client.clone(),
                        &s.user.username,
                        notify.clone(),
                    ),
                    client,
                    user: s.user,
                })
            });
        Self {
            downloads_dir,
            notify,
            file,
            trace: RwLock::new(Self::new_trace()),
            conn: RwLock::new(conn),
        }
    }

    fn new_trace() -> tonearm_core::diagnostics::Trace {
        tonearm_core::diagnostics::Journal::default()
            .trace(tonearm_cast::connect::incarnation().unwrap_or_default())
    }
    pub fn trace(&self) -> tonearm_core::diagnostics::Trace {
        self.trace
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    pub fn reset_trace(&self) -> String {
        let mut current = self
            .trace
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *current = Self::new_trace();
        current.id().to_owned()
    }
    fn read(&self) -> Option<Connection> {
        self.conn
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn downloads(&self) -> Result<Arc<Downloads>, String> {
        self.read()
            .map(|c| c.downloads)
            .ok_or_else(|| "Connect to a server first.".into())
    }

    pub(super) fn client(&self) -> Result<Client, String> {
        self.read()
            .map(|c| c.client)
            .ok_or_else(|| "Connect to a server first.".to_owned())
    }

    /// Independent, seekable input for a direct cast. An optional lighting
    /// request must never change playback quality, the cache or offline state.
    pub(super) fn meter_input(&self, id: i64) -> Option<Box<dyn StreamReader>> {
        let conn = self.read()?;
        if let Some(path) = conn.downloads.file(id) {
            return Some(Box::new(LocalFile::new(fs::File::open(path).ok()?).ok()?));
        }
        if conn.offline.load(Ordering::Acquire) || conn.client.offline() {
            return None;
        }
        let reader = if tonearm_core::is_provider_id(id) {
            let tonearm_client::ProviderStream::Track(reader, _) =
                conn.client.provider_stream(id).ok()?
            else {
                return None;
            };
            reader
        } else {
            conn.client.stream(id).ok()?
        };
        Some(Box::new(ServerStream(reader)))
    }

    /// The stable identity and authenticated client come from the same connection.
    /// A session token never goes into the offline play file.
    pub(super) fn history_connection(&self) -> Option<(String, Client)> {
        let c = self.read()?;
        let key = serde_json::json!([c.client.base_url(), c.user.id, c.user.username]);
        Some((key.to_string(), c.client))
    }

    pub fn info(&self) -> Option<ServerInfo> {
        self.read().map(|c| c.info())
    }

    /// The connected server's version, or none without a server.
    pub fn version(&self) -> Result<Option<String>, String> {
        let Some(client) = self.read().map(|c| c.client.clone()) else {
            return Ok(None);
        };
        client
            .health()
            .map(|health| Some(health.version))
            .map_err(|e| e.to_string())
    }

    /// Checks the address, signs in and saves the session.
    pub fn connect(
        &self,
        url: &str,
        username: &str,
        password: &str,
        check_certificate: bool,
    ) -> Result<ServerInfo, String> {
        let mut client = Client::with_options(url, check_certificate).map_err(|e| e.to_string())?;
        client.health().map_err(|e| e.to_string())?;
        let user = client
            .login(username.trim(), password)
            .map_err(|e| e.to_string())?;
        let saved = Saved {
            url: client.base_url().to_owned(),
            token: client.token().unwrap_or_default().to_owned(),
            user: user.clone(),
            check_certificate,
        };
        let mut guard = self
            .conn
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::save_json(&self.file, &saved)
            .map_err(|e| format!("Signed in, but the session couldn't be saved: {e}"))?;
        if let Some(old) = guard.take() {
            old.downloads.close();
        }
        let downloads = Downloads::open(
            &self.downloads_dir,
            client.clone(),
            &user.username,
            self.notify.clone(),
        );
        let connection = Connection {
            offline: Arc::default(),
            reported: Arc::default(),
            downloads,
            client,
            user,
        };
        let info = connection.info();
        *guard = Some(connection);
        Ok(info)
    }

    /// Signs out on the server (best effort) and forgets the session.
    pub fn disconnect(&self) {
        let conn = {
            let mut active = self
                .conn
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let conn = active.take();
            if let Some(c) = &conn {
                c.downloads.close();
            }
            let _ = std::fs::remove_file(&self.file);
            conn
        };
        if let Some(mut c) = conn {
            c.client.logout();
        }
    }

    /// Reads an API path as JSON, consulting downloaded tracks when offline.
    pub fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        // Queries carry untrusted but legitimate file names and search terms.
        // Only the route can escape the API prefix through a parent segment.
        let route = path.split_once('?').map_or(path, |(p, _)| p);
        if route.replace("%2e", ".").replace("%2E", ".").contains("..") || route.contains('\\') {
            return Err("That path isn't allowed.".into());
        }
        let conn = self.read().ok_or("Connect to a server first.")?;
        let lyrics_id = route
            .strip_prefix("tracks/")
            .and_then(|p| p.strip_suffix("/lyrics"))
            .and_then(|p| p.parse().ok());
        let result = conn.client.get_json(path);
        if let (Some(id), Ok(lyrics)) = (lyrics_id, &result) {
            conn.downloads.cache_lyrics(id, lyrics);
        }
        conn.offline.store(
            matches!(&result, Err(tonearm_client::ClientError::Network(_))),
            Ordering::Release,
        );
        match result {
            Err(tonearm_client::ClientError::Network(e)) => {
                if let Some(lyrics) = lyrics_id.and_then(|id| conn.downloads.lyrics(id)) {
                    return Ok(lyrics);
                }
                if let Some(data) = conn.downloads.offline_extras(path) {
                    return Ok(data);
                }
                let offline = if let Some(ids) = path.strip_prefix("cast/queue/tracks?ids=") {
                    let tracks: Option<Vec<_>> = ids
                        .split(',')
                        .map(|id| id.parse().ok().and_then(|id| conn.downloads.metadata(id)))
                        .collect();
                    tracks.map(|tracks| serde_json::json!(tracks))
                } else if let Some(id) = path
                    .strip_prefix("tracks/")
                    .and_then(|p| p.strip_suffix("/analysis"))
                    .and_then(|p| p.parse().ok())
                {
                    conn.downloads.analysis(id)
                } else {
                    path.strip_prefix("tracks/")
                        .and_then(|id| id.parse().ok())
                        .and_then(|id| conn.downloads.metadata(id))
                        .map(|track| serde_json::json!(track))
                };
                offline.ok_or_else(|| tonearm_client::ClientError::Network(e).to_string())
            }
            result => result.map_err(|e| e.to_string()),
        }
    }

    pub fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        if (method == "POST"
            && matches!(
                path,
                "providers/ambient/mix" | "sendspin" | "library/editions/compare"
            ))
            || (method == "POST" && path == "integrations" && integration_request(body))
            || sharing_request(method, path)
            || matches!(
                (method, path),
                (
                    "PUT" | "DELETE",
                    "providers/ytmusic/account" | "providers/tunein/account"
                ) | ("PUT", "lighting")
            )
        {
            // Shared provider credentials and configuration stay in server admin.
            // The receiver page's light controls save the server's lights; the
            // server only accepts that from an admin.
        } else if tonearm_listening::is_listening_path(path) {
            tonearm_listening::request(method, path, body.cloned()).map_err(|e| e.to_string())?;
        } else {
            tonearm_playlists::Route::parse(method, path).map_err(|e| e.to_string())?;
        }
        let conn = self.read().ok_or("Connect to a server first.")?;
        let result = conn.client.send_json(method, path, body);
        conn.offline.store(
            matches!(&result, Err(tonearm_client::ClientError::Network(_))),
            Ordering::Release,
        );
        result.map_err(|e| e.to_string())
    }

    /// Tells the server what this app is playing, for its Now streaming page.
    /// The app's name and this device's name are added here.
    /// Returns what an admin asked this app to do (`pause` or `stop`), if anything.
    pub fn report(&self, report: Option<serde_json::Value>) -> Result<Option<String>, String> {
        let conn = self.read().ok_or("Connect to a server first.")?;
        let mut last = conn
            .reported
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let current = report
            .filter(|r| r["trackId"].as_i64().is_some_and(|id| id > 0) && r["state"] != "stopped");
        let retiring = current.is_none();
        let mut body = if let Some(active) = current {
            // A lost reply can still mean the server accepted the report.
            *last = active["trackId"].as_i64();
            active
        } else if let Some(id) = *last {
            // Never send the device library ID, position or output. A pending
            // command on the old stream no longer controls the current player.
            serde_json::json!({"trackId":id, "positionMs":0, "state":"stopped"})
        } else {
            return Ok(None);
        };
        body["traceId"] = self.trace().id().into();
        body["app"] = app_name().into();
        body["device"] = device_name().into();
        let reply = conn
            .client
            .post_json("playback", &body)
            .map_err(|e| e.to_string())?;
        if retiring {
            *last = None;
            return Ok(None);
        }
        Ok(reply["command"].as_str().map(str::to_owned))
    }

    pub(crate) fn material(&self, album: i64, id: &str) -> Result<Vec<u8>, String> {
        let c = self.read().ok_or("Connect to a server first.")?;
        if let Some(bytes) = c.downloads.material(album, id) {
            return Ok(bytes);
        }
        c.client
            .get_bytes(&format!("albums/{album}/materials/{id}"))
            .map(|(bytes, _)| bytes)
            .map_err(|e| e.to_string())
    }

    /// Fetches artwork bytes and their content type.
    pub fn artwork(&self, id: i64, size: Option<u32>) -> Result<(Vec<u8>, Option<String>), String> {
        let path = match size {
            Some(s) => format!("artwork/{id}?size={s}"),
            None => format!("artwork/{id}"),
        };
        let conn = self.read().ok_or("Connect to a server first.")?;
        let cached = || {
            conn.downloads
                .cover(id)
                .map(|bytes| (bytes, Some("image/jpeg".into())))
        };
        if let Some(image) = cached() {
            return Ok(image);
        }
        match conn.client.get_bytes(&path) {
            Err(tonearm_client::ClientError::Network(e)) => {
                cached().ok_or_else(|| tonearm_client::ClientError::Network(e).to_string())
            }
            result => result.map_err(|e| e.to_string()),
        }
    }

    /// A stream opener for a track, for the engine's queue.
    pub fn track(&self, id: i64, file_name: &str) -> Result<ServerTrack, String> {
        let conn = self.read().ok_or("Connect to a server first.")?;
        let client = conn.client;
        Ok(ServerTrack {
            trace: self.trace(),
            offline: conn.offline,
            downloads: conn.downloads,
            replacement: Arc::default(),
            local: AtomicBool::new(false),
            cached: AtomicBool::new(false),
            bitrate: std::sync::atomic::AtomicU32::new(0),
            host: host_of(client.base_url()).to_owned(),
            client,
            id,
            extension: Path::new(file_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase),
        })
    }
}

fn app_name() -> String {
    let os = match std::env::consts::OS {
        "android" if crate::television() => "Android TV",
        "linux" => "Linux",
        "windows" => "Windows",
        "macos" => "macOS",
        "android" => "Android",
        "ios" => "iOS",
        other => other,
    };
    format!("Tonearm for {os}")
}

/// This computer's name, so listeners can tell their devices apart.
#[cfg(target_os = "android")]
pub(super) fn device_name() -> String {
    crate::android::device_name()
}

#[cfg(not(target_os = "android"))]
pub(super) fn device_name() -> String {
    let from_file = || {
        ["/etc/hostname", "/proc/sys/kernel/hostname"]
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
    };
    std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok())
        .or_else(from_file)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "This device".into())
}

/// A server track the engine can open.
#[derive(Debug)]
pub struct ServerTrack {
    trace: tonearm_core::diagnostics::Trace,
    offline: Arc<AtomicBool>,
    downloads: Arc<Downloads>,
    replacement: Arc<AtomicBool>,
    local: AtomicBool,
    cached: AtomicBool,
    bitrate: std::sync::atomic::AtomicU32,
    client: Client,
    host: String,
    id: i64,
    extension: Option<String>,
}

struct ServerStream(RangeReader);

struct LiveStream(std::sync::Mutex<Box<dyn Read + Send>>, Client);

impl Read for LiveStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.1.offline() {
            return Ok(0);
        }
        self.0
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .read(buf)
    }
}
impl Seek for LiveStream {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}
impl StreamReader for LiveStream {
    fn byte_len(&self) -> Option<u64> {
        None
    }
    fn is_seekable(&self) -> bool {
        false
    }
}

impl Read for ServerStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for ServerStream {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

impl StreamReader for ServerStream {
    fn byte_len(&self) -> Option<u64> {
        Some(self.0.len())
    }

    fn buffer_monitor(&self) -> Option<tonearm_engine::BufferMonitor> {
        Some(Box::new(self.0.buffer_monitor()))
    }
}

pub(crate) struct LocalFile(fs::File, u64);
impl LocalFile {
    pub(crate) fn new(mut file: fs::File) -> tonearm_core::Result<Self> {
        let len = file
            .seek(SeekFrom::End(0))
            .and_then(|len| file.rewind().map(|()| len))
            .map_err(|e| tonearm_core::Error::Decode(e.to_string()))?;
        Ok(Self(file, len))
    }
}
impl Read for LocalFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}
impl Seek for LocalFile {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}
impl StreamReader for LocalFile {
    fn byte_len(&self) -> Option<u64> {
        Some(self.1)
    }
}
impl StreamOpener for ServerTrack {
    fn smart_fade_analysis(
        &self,
        start_ms: u64,
        end_ms: Option<u64>,
        active: &dyn Fn() -> bool,
    ) -> Option<tonearm_core::smart_fade::Analysis> {
        if !active() || tonearm_core::is_provider_id(self.id) {
            return None;
        }
        if let Some(saved) = self.downloads.smart_fade(
            self.id,
            self.extension.as_deref(),
            start_ms,
            end_ms,
            Some(active),
        ) {
            return Some(saved);
        }
        // Fetch only the server's measurements. A pending result prioritises
        // background analysis there. A failed request never takes us offline.
        let path = format!("tracks/{}/analysis", self.id);
        for delay in [0, 5, 15, 30] {
            for _ in 0..delay {
                if !active() {
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if !active() || self.client.offline() || self.offline.load(Ordering::Acquire) {
                return None;
            }
            let mut result = self.client.get_json(&path).ok()?;
            if !result["smartFade"].is_null() {
                return serde_json::from_value(result["smartFade"].take()).ok();
            }
            if !matches!(result["status"].as_str(), Some("ready" | "pending")) {
                break;
            }
        }
        None
    }

    fn cached_loudness(&self) -> Option<tonearm_core::loudness::Loudness> {
        if !self.local.load(Ordering::Relaxed) {
            return None;
        }
        let mut track = self.downloads.metadata(self.id)?;
        serde_json::from_value(track.metadata.remove("loudness")?).ok()
    }

    fn ambient(&self) -> bool {
        // The ambient provider alone emits PCM containers. Ordinary WAV
        // library files also have this extension but are not provider IDs.
        tonearm_core::is_provider_id(self.id)
            && matches!(self.extension.as_deref(), Some("wav" | "caf"))
    }

    fn open(&self) -> tonearm_core::Result<Box<dyn StreamReader>> {
        self.replacement.store(false, Ordering::Relaxed);
        self.cached.store(false, Ordering::Relaxed);
        self.bitrate.store(0, Ordering::Relaxed);
        if let Some((path, q)) = self.downloads.saved(self.id)
            && let Ok(f) = fs::File::open(path)
            && let Ok(meta) = f.metadata()
        {
            self.trace
                .record(tonearm_core::diagnostics::Metric::Download, 1);
            self.local.store(true, Ordering::Relaxed);
            self.bitrate
                .store(u32::from(q.kbps().unwrap_or(0)), Ordering::Relaxed);
            return Ok(Box::new(LocalFile(f, meta.len())));
        }
        self.local.store(false, Ordering::Relaxed);
        if self.client.offline() || self.offline.load(Ordering::Acquire) {
            return Err(tonearm_core::Error::UnavailableOffline);
        }
        if tonearm_core::is_provider_id(self.id) {
            let stream = self.client.provider_stream(self.id).map_err(|e| match e {
                tonearm_client::ClientError::Unauthorized
                | tonearm_client::ClientError::Server {
                    status: 403 | 409 | 429,
                    ..
                } => tonearm_core::Error::ProviderUnavailable(e.to_string()),
                tonearm_client::ClientError::Network(_) => {
                    self.offline.store(true, Ordering::Release);
                    tonearm_core::Error::UnavailableOffline
                }
                _ => tonearm_core::Error::Decode(e.to_string()),
            })?;
            return Ok(match stream {
                tonearm_client::ProviderStream::Live(reader) => Box::new(LiveStream(
                    std::sync::Mutex::new(reader),
                    self.client.clone(),
                )),
                tonearm_client::ProviderStream::Track(reader, bitrate) => {
                    self.bitrate
                        .store(bitrate.unwrap_or_default(), Ordering::Relaxed);
                    Box::new(ServerStream(reader))
                }
            });
        }
        let (quality, _) = self.downloads.streaming();
        self.bitrate
            .store(u32::from(quality.kbps().unwrap_or(0)), Ordering::Relaxed);
        let cache = &self.downloads.cache;
        if let Some(file) = cache.file(&self.client, self.id, quality) {
            self.cached.store(true, Ordering::Relaxed);
            return Ok(Box::new(LocalFile::new(file)?));
        }
        let downloads = self.downloads.clone();
        let trace = self.trace.clone();
        let replacement = self.replacement.clone();
        let started = std::time::Instant::now();
        let id = self.id;
        self.client
            .stream_recoverable(
                self.id,
                quality,
                |version, len| {
                    Some(crate::diagnostics::monitor(
                        self.trace.clone(),
                        started,
                        len,
                        cache.observe(self.id, quality, version, len),
                    ))
                },
                Some(Arc::new(move |recovered| {
                    use tonearm_core::diagnostics::Metric;
                    trace.record(
                        if recovered {
                            Metric::Reconnected
                        } else {
                            Metric::Retry
                        },
                        0,
                    );
                    let available = !recovered && downloads.saved(id).is_some();
                    replacement.store(available, Ordering::Release);
                    available
                })),
            )
            .map(|r| Box::new(ServerStream(r)) as Box<dyn StreamReader>)
            .map_err(|e| match e {
                tonearm_client::ClientError::Network(_) => {
                    self.offline.store(true, Ordering::Release);
                    tonearm_core::Error::UnavailableOffline
                }
                other => tonearm_core::Error::Decode(other.to_string()),
            })
    }

    fn prefer_local(&self) -> bool {
        !self.local.load(Ordering::Relaxed)
            && !self.cached.load(Ordering::Relaxed)
            && (self.replacement.load(Ordering::Acquire)
                || self.client.offline()
                || self.offline.load(Ordering::Acquire))
            && self.downloads.saved(self.id).is_some()
    }

    fn unavailable_offline(&self) -> bool {
        (self.client.offline() || self.offline.load(Ordering::Acquire))
            && self.downloads.file(self.id).is_none()
    }

    fn prefetch(&self, active: &dyn Fn() -> bool) {
        if tonearm_core::is_provider_id(self.id)
            || !self.downloads.streaming().1
            || self.downloads.file(self.id).is_some()
        {
            return;
        }
        // Let the two decoder buffers fill first. Rapid skips drop the weak
        // queue token before any extra HTTP request is sent.
        for _ in 0..15 {
            if !active() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let (quality, enabled) = self.downloads.streaming();
        if enabled {
            self.downloads
                .cache
                .prefetch(&self.client, self.id, quality, &|| {
                    active()
                        && !self.offline.load(Ordering::Acquire)
                        && self.downloads.streaming() == (quality, true)
                });
        }
    }

    fn transcoding(&self) -> Option<String> {
        let bitrate = self.bitrate.load(Ordering::Relaxed);
        (bitrate > 0 && !tonearm_core::is_provider_id(self.id))
            .then(|| format!("MP3 · {bitrate} kbps · 48 kHz stereo"))
    }

    fn extension(&self) -> Option<String> {
        if self.transcoding().is_some() {
            Some("mp3".into())
        } else if self.live() {
            None
        } else {
            self.extension.clone()
        }
    }

    fn live(&self) -> bool {
        tonearm_core::is_provider_id(self.id) && self.extension.as_deref() == Some("radio")
    }

    fn local_original(&self) -> bool {
        self.local.load(Ordering::Relaxed) && self.transcoding().is_none()
    }

    fn describe(&self) -> String {
        if self.live() {
            format!("Live radio via {}", self.host)
        } else if tonearm_core::is_provider_id(self.id) {
            let bitrate = self.bitrate.load(Ordering::Relaxed);
            let rate = if bitrate == 0 {
                String::new()
            } else {
                format!(" {bitrate} kbps")
            };
            let format = match self.extension.as_deref() {
                Some("flac") => "Internet Archive · FLAC",
                Some("mp3") => "Internet Archive · MP3",
                Some("wav" | "caf") => "Ambient sound · PCM",
                _ => "YouTube Music · AAC",
            };
            format!("{format}{rate} via {}", self.host)
        } else if let Some(conversion) = self.transcoding() {
            let from = if self.local.load(Ordering::Relaxed) {
                "Downloaded"
            } else if self.cached.load(Ordering::Relaxed) {
                "Cached"
            } else {
                "Streamed"
            };
            format!("{from} · converted on the server to {conversion}")
        } else if self.cached.load(Ordering::Relaxed) {
            "Cached original on this device".into()
        } else if self.local_original() {
            "Downloaded original on this device".into()
        } else {
            format!("Streamed from {} · original file", self.host)
        }
    }
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod provider_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_integrations_keep_administration_and_device_uploads_out_of_the_bridge() {
        for allowed in [
            "status",
            "podcastAdd",
            "podcastReplace",
            "listenBrainzSharing",
            "discogsRelease",
        ] {
            assert!(super::integration_request(Some(
                &serde_json::json!({"type":allowed})
            )));
        }
        for restricted in ["discogsMatch", "discogsLink", "deviceListens"] {
            assert!(!super::integration_request(Some(
                &serde_json::json!({"type":restricted})
            )));
        }
    }

    #[test]
    fn sharing_requests_only_accept_host_and_membership_paths() {
        let playlist = format!("playlists/{}/members", "e".repeat(32));
        let room = format!("rooms/room_{}", "_".repeat(43));
        assert!(sharing_request("GET", &playlist));
        assert!(sharing_request("GET", "rooms"));
        assert!(sharing_request("POST", "jukebox/cards"));
        assert!(sharing_request(
            "POST",
            &format!("jukebox/cards/{}/play", "a".repeat(32))
        ));
        assert!(!sharing_request("POST", "jukebox/reader"));
        assert!(sharing_request(
            "PUT",
            &format!("jukebox/pairings/{}", "a".repeat(32))
        ));
        assert!(!sharing_request(
            "PUT",
            &format!("jukebox/admin/cards/{}", "a".repeat(32))
        ));
        assert!(!sharing_request("POST", "home-assistant"));
        assert!(!sharing_request("POST", "jukebox/cards/../play"));
        assert!(sharing_request("GET", &room));
        assert!(sharing_request("PUT", &playlist));
        assert!(sharing_request("DELETE", &format!("{playlist}/23")));
        assert!(sharing_request("POST", "rooms"));
        assert!(sharing_request("DELETE", &room));
        assert!(sharing_request("POST", &room));
        let station = format!("broadcasts/{}", "e".repeat(32));
        assert!(sharing_request("GET", &format!("{station}/live")));
        assert!(sharing_request("POST", &format!("{station}/requests")));
        assert!(!sharing_request("PUT", &format!("{station}/requests")));
        for path in [
            &format!("{station}/members/-1"),
            &format!("{station}/../users"),
            &format!("{station}/live?debug"),
            "broadcasts/invalid",
            "rooms/clock",
            "rooms/../users",
            "rooms/room_..",
            &format!("{room}/guest"),
            &format!("{room}?secret"),
            &format!("{playlist}/-1"),
            &format!("{playlist}/12%2F.."),
            "playlists/../members",
        ] {
            assert!(
                !sharing_request("GET", path)
                    && !sharing_request("POST", path)
                    && !sharing_request("DELETE", path)
                    && !sharing_request("PUT", path)
            );
        }
    }

    #[test]
    fn hosts_are_shown_without_scheme() {
        assert_eq!(host_of("http://nas.local:8350"), "nas.local:8350");
    }

    /// A real server on a local port; the app signs in, saves the session,
    /// and the engine plays a server track through the app's stream source.
    #[test]
    fn plays_server_tracks_bit_perfect() {
        use tonearm_server::config::{Config, InitialAdmin, Paths, Settings};

        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("music/Artist/Album");
        std::fs::create_dir_all(&album).unwrap();
        let samples = tonearm_engine::testing::signal(150_000, 2, 24, 3);
        tonearm_engine::testing::write_flac(&album.join("01.flac"), 96_000, 24, 2, &samples);
        let config_dir = dir.path().join("config");
        std::fs::create_dir_all(config_dir.join("cache")).unwrap();
        let mut config = Config::default();
        config.mdns.enabled = false;
        config.library.roots = vec![dir.path().join("music")];
        let settings = Settings {
            config,
            paths: Paths {
                database: config_dir.join("tonearm.db"),
                cache_dir: config_dir.join("cache"),
                config_dir,
            },
            initial_admin: Some(InitialAdmin {
                username: "admin".into(),
                password: "correct horse".into(),
            }),
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let url = rt.block_on(async {
            let state = tonearm_server::AppState::start(settings).await.unwrap();
            state.scanner.start(false, None).await.unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let app = tonearm_server::router(state);
            tokio::spawn(async move { axum::serve(listener, app).await });
            format!("http://{addr}")
        });

        let app_dir = dir.path().join("app");
        let server = Server::load(&app_dir);
        assert!(server.connect(&url, "admin", "wrong", true).is_err());
        let info = server
            .connect(&url, "admin", "correct horse", true)
            .unwrap();
        assert_eq!(info.username, "admin");
        // The saved session is picked up by the next run.
        assert_eq!(Server::load(&app_dir).info(), Some(info));

        let mut track = serde_json::Value::Null;
        for _ in 0..200 {
            let albums = server.get("albums").unwrap();
            if let Some(id) = albums["items"][0]["id"].as_i64() {
                track = server.get(&format!("albums/{id}")).unwrap()["tracks"][0].clone();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let id = track["id"].as_i64().expect("scanned track");
        check_playlist_requests(&server, &track);
        check_listening_requests(&server, &track);
        let opener = server
            .track(id, track["fileName"].as_str().unwrap())
            .unwrap();
        assert!(
            tonearm_engine::StreamOpener::describe(&opener).starts_with("Streamed from 127.0.0.1")
        );

        let downloaded = server.downloads().unwrap();
        // A saved cover works for all requested sizes (and the original URL) while the
        // live server has no artwork row for this ID. No request should reach it.
        let account_dir = std::fs::read_dir(app_dir.join("downloads"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .unwrap();
        let cover = tonearm_library::testing::png(2, 2, [10, 20, 30]);
        let jpeg = tonearm_library::artwork::thumbnail(&cover, 2).unwrap();
        std::fs::write(account_dir.join("cover-412.jpg"), &jpeg).unwrap();
        assert_eq!(downloaded.cover(412).as_ref(), Some(&jpeg));
        for size in [None, Some(256), Some(2048)] {
            assert_eq!(server.artwork(412, size).unwrap().0, jpeg);
        }
        drop(downloaded);
        assert_samples(opener, id, &samples, false);
        verify_offline(server, rt, &app_dir, &album, &url, &track, &samples);
    }

    fn check_listening_requests(server: &Server, track: &serde_json::Value) {
        use serde_json::json;
        let path = format!("favourites/track/{}", track["id"]);
        assert!(server.send("PUT", &path, None).unwrap().is_null());
        let favs = server.send("GET", "favourites?kind=track", None).unwrap();
        assert_eq!(favs["items"][0]["item"], *track);
        let rules = json!({"match":"all","rules":[{"field":"favourite","op":"is","value":true}],"sort":"title","limit":null});
        let made = server
            .send(
                "POST",
                "smart-playlists",
                Some(&json!({"name":"Hearts","rules":rules})),
            )
            .unwrap();
        assert!(made["createdAt"].is_i64());
        let id = made["id"].as_str().unwrap();
        let mix = server
            .send("GET", &format!("mixes/smart-{id}"), None)
            .unwrap();
        assert_eq!(mix["tracks"][0], *track);
        let picks = server
            .send("POST", "discovery/picks", Some(&json!({})))
            .unwrap();
        assert_eq!(picks["entries"][0]["track"]["id"], track["id"]);
        let draft = json!({"name":"Hearts FM","timeZone":"UTC","programmes":[
            {"name":"My favourites","days":[1],"minute":0,"source":{"kind":"mix","id":format!("smart-{id}")}}
        ]});
        let created = server.send("POST", "broadcasts", Some(&draft)).unwrap();
        let broadcast = format!("broadcasts/{}", created["id"].as_str().unwrap());
        let live = server
            .send("GET", &format!("{broadcast}/live"), None)
            .unwrap();
        assert_eq!(live["queue"][0]["track"]["id"], track["id"]);
        let rows: Vec<_> = live["queue"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["track"].clone())
            .collect();
        let (items, _) = crate::connect::queue_rows(&rows).unwrap();
        assert_eq!(items.len(), 6);
        assert!(server.send("DELETE", &broadcast, None).unwrap().is_null());
        let batch = json!({"plays":[{"id":"test","trackId":track["id"],"startedAt":10,"playedMs":1000,"counted":true}]});
        assert_eq!(
            server.send("POST", "plays", Some(&batch)).unwrap()["recorded"],
            1
        );
        assert_eq!(
            server.send("GET", "plays?limit=1&before=11", None).unwrap()["plays"][0]["track"],
            *track
        );
        assert_eq!(
            server.send("GET", "stats?period=all", None).unwrap()["tracks"][0]["plays"],
            1
        );
        assert!(server.send("DELETE", "plays", None).unwrap().is_null());
        assert!(server.send("DELETE", &path, None).unwrap().is_null());
        assert!(
            server
                .send("DELETE", &format!("smart-playlists/{id}"), None)
                .unwrap()
                .is_null()
        );
        for path in [
            "plays/../users",
            "plays/%2e%2e",
            "plays?other=1",
            "favourites/track/1?x=y",
            "smart-playlists/a/b",
        ] {
            assert!(server.send("DELETE", path, None).is_err());
        }
    }

    fn check_playlist_requests(server: &Server, track: &serde_json::Value) {
        use serde_json::json;
        let playlist = server
            .send(
                "POST",
                "playlists",
                Some(&json!({"name":"From app","trackIds":[track["id"]]})),
            )
            .unwrap();
        let path = format!("playlists/{}", playlist["id"].as_str().unwrap());
        assert_eq!(playlist["entries"][0]["track"], *track);
        assert_eq!(server.send("GET", &path, None).unwrap(), playlist);
        assert_eq!(
            server
                .send("PATCH", &path, Some(&json!({"name":"Renamed"})))
                .unwrap()["name"],
            "Renamed"
        );
        assert_eq!(
            server
                .send(
                    "PUT",
                    &format!("{path}/order"),
                    Some(&json!({"entryIds":[]}))
                )
                .unwrap_err(),
            "This playlist changed on another device. Open it again to see the changes."
        );
        assert!(server.send("DELETE", &path, None).unwrap().is_null());
        for path in [
            "users/1",
            "playlists-admin",
            "playlists/../users",
            "playlists/%2e%2e",
            "playlists/a?x",
            "playlists//",
        ] {
            assert_eq!(
                server.send("DELETE", path, None).unwrap_err(),
                "That playlist request isn't allowed."
            );
        }
    }

    fn assert_samples(opener: ServerTrack, id: i64, samples: &[i32], local: bool) {
        let opener = Arc::new(opener);
        let output = tonearm_engine::MemoryOutput::new();
        let (player, events) = tonearm_engine::Player::spawn(Box::new(output.clone()));
        player.send(tonearm_engine::Command::Load {
            queue: vec![tonearm_engine::TrackSpec {
                id: id.to_string(),
                source: tonearm_engine::TrackSource::Stream(opener.clone()),
                start_ms: 0,
                album_id: None,
                loudness: tonearm_core::loudness::Loudness::default(),
                replay_gain: tonearm_core::loudness::ReplayGain::default(),
                end_ms: None,
            }],
            start: 0,
            play: true,
        });
        let mut path = None;
        loop {
            match events
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
            {
                tonearm_engine::Event::Error { message, .. } => panic!("{message}"),
                tonearm_engine::Event::SignalPath(p) => path = Some(p),
                tonearm_engine::Event::QueueEnded => break,
                _ => {}
            }
        }
        drop(player);
        let path = path.unwrap();
        assert_eq!(
            path.overall(),
            tonearm_core::signal_path::StageStatus::BitPerfect
        );
        assert!(output.log().int == samples, "decoded samples differ");
        assert_eq!(opener.local_original(), local);
        let transport = path
            .stages
            .iter()
            .find(|s| s.kind == tonearm_core::signal_path::StageKind::Transport)
            .unwrap();
        assert_eq!(transport.summary.starts_with("Downloaded"), local);
    }

    fn verify_offline(
        server: Server,
        rt: tokio::runtime::Runtime,
        app_dir: &Path,
        album: &Path,
        url: &str,
        track: &serde_json::Value,
        samples: &[i32],
    ) {
        let id = track["id"].as_i64().unwrap();
        // Download the same original, close the server and reopen the saved desktop/mobile library.
        let downloads = server.downloads().unwrap();
        let account = serde_json::json!([url, "admin"]).to_string();
        let act = |v| downloads.apply(&account, serde_json::from_value(v).unwrap());
        let add = |key: &str| serde_json::json!({"kind":"add","info":{"key":key,"kind":"album","title":"Album","subtitle":"","artworkId":null,"seed":"album"},"tracks":[track]});
        act(serde_json::json!({"kind":"setPaused","paused":true})).unwrap();
        act(serde_json::json!({"kind":"setLimit","bytes":2})).unwrap();
        assert!(act(add("album:1")).is_err());
        act(serde_json::json!({"kind":"setLimit","bytes":null})).unwrap();
        act(add("album:1")).unwrap();
        act(add("track:1")).unwrap();
        assert!(downloads.file(id).is_none());
        act(serde_json::json!({"kind":"setPaused","paused":false})).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while downloads.file(id).is_none() {
            assert!(
                std::time::Instant::now() < until,
                "{:?}",
                downloads.snapshot(&account)
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            std::fs::read(downloads.file(id).unwrap()).unwrap(),
            std::fs::read(album.join("01.flac")).unwrap()
        );
        act(serde_json::json!({"kind":"remove","key":"album:1"})).unwrap();
        assert!(downloads.file(id).is_some());
        assert!(downloads.snapshot("another library").is_err());
        drop(server);
        drop(rt);
        let reopened = Server::load(app_dir);
        assert!(
            reopened
                .send(
                    "POST",
                    "playlists",
                    Some(&serde_json::json!({"name":"Offline"}))
                )
                .unwrap_err()
                .starts_with("Can't reach the server")
        );
        let downloads = reopened.downloads().unwrap();
        assert_eq!(
            reopened
                .get(&format!("cast/queue/tracks?ids={id}"))
                .unwrap()[0]["id"],
            id
        );
        assert_samples(reopened.track(id, "01.flac").unwrap(), id, samples, true);
        downloads
            .apply(&account, crate::downloads::Action::RemoveAll)
            .unwrap();
        assert!(downloads.file(id).is_none());
        reopened.disconnect();
        assert_eq!(Server::load(app_dir).info(), None);
    }

    #[test]
    fn missing_session_file_means_not_connected() {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::load(dir.path());
        assert_eq!(s.info(), None);
        assert!(s.get("albums").is_err());
    }

    #[test]
    fn receiver_light_controls_may_save_the_servers_lights() {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::load(dir.path());
        // Allowed through: it only fails for want of a server.
        assert_eq!(
            s.send("PUT", "lighting", Some(&serde_json::json!([]))),
            Err("Connect to a server first.".into())
        );
        for (method, path) in [("POST", "lighting/discover"), ("DELETE", "lighting")] {
            assert_ne!(
                s.send(method, path, None),
                Err("Connect to a server first.".into())
            );
        }
    }
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod offline_tests;

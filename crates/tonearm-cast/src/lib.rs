//! Shared LAN receiver discovery, transport and playback for both casting hosts.
pub mod blend;
mod check;
mod chromecast;
pub mod connect;
mod discovery;
pub mod representation;
mod session;
#[cfg(feature = "testing")]
pub mod testing;
mod timeline;
pub mod upnp;

use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;
use utoipa::ToSchema;

pub use check::Availability;
pub use discovery::discover;
pub use session::{Command, Control, Host, Playback, Repeat, Snapshot, State};
pub use timeline::{MixPart, MixSource, MixedMedia, Timeline};

pub type Result<T> = std::result::Result<T, String>;
const TIMEOUT: Duration = Duration::from_secs(5);
const CAST_PORT: u16 = 8009;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Protocol {
    Upnp,
    Chromecast,
}

/// The address is the device description URL for UPnP, or host:port for Cast.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub address: String,
    /// True only when the Cast advertisement explicitly rules out video.
    #[serde(
        default,
        rename = "audioOnly",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub audio_only: bool,
}

fn http_url(address: &str) -> Result<Url> {
    let url = Url::parse(address.trim()).map_err(|_| "Enter a full device description URL.")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("Enter an HTTP device description URL without credentials.".into());
    }
    Ok(url)
}

fn cast_address(address: &str) -> Result<(String, u16)> {
    let invalid = "Enter a Chromecast hostname or IP address and optional port.";
    let url = Url::parse(&format!("tcp://{}", address.trim())).map_err(|_| invalid)?;
    if url.host().is_none()
        || !url.path().is_empty()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid.into());
    }
    Ok((
        url.host_str()
            .unwrap_or_default()
            .trim_matches(['[', ']'])
            .to_ascii_lowercase(),
        url.port().unwrap_or(CAST_PORT),
    ))
}

fn socket_address(host: &str, port: u16) -> Result<SocketAddr> {
    (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .find(|a| !a.ip().is_unspecified() && !a.ip().is_multicast())
        .ok_or_else(|| "The receiver address could not be resolved.".into())
}

impl Device {
    /// Resolves a manually entered receiver and verifies its control service.
    /// # Errors
    /// Returns an error when the address or device response is invalid.
    pub fn probe(protocol: Protocol, address: &str) -> Result<Self> {
        match protocol {
            Protocol::Upnp => Ok(upnp::Renderer::probe(address)?.0),
            Protocol::Chromecast => {
                let (host, port) = cast_address(address)?;
                let peer = socket_address(&host, port)?;
                let mut connection = chromecast::Connection::connect(peer)?;
                connection.receiver_status()?;
                Ok(Self {
                    id: format!("cast@{peer}"),
                    name: host,
                    protocol,
                    address: peer.to_string(),
                    audio_only: false,
                })
            }
        }
    }

    /// The local interface used to reach this receiver, including on multihomed hosts.
    /// # Errors
    /// Returns an error when the host has no route to the receiver.
    pub fn local_ip(&self) -> Result<IpAddr> {
        let peer = match self.protocol {
            Protocol::Chromecast => {
                let (host, port) = cast_address(&self.address)?;
                socket_address(&host, port)?
            }
            Protocol::Upnp => {
                let url = http_url(&self.address)?;
                socket_address(
                    url.host_str().unwrap_or_default(),
                    url.port_or_known_default().unwrap_or(80),
                )?
            }
        };
        let socket = UdpSocket::bind(if peer.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })
        .map_err(|e| e.to_string())?;
        socket.connect(peer).map_err(|e| e.to_string())?;
        Ok(socket.local_addr().map_err(|e| e.to_string())?.ip())
    }
}

/// A capability belongs to a single playing item. Losing the last owner revokes it.
#[derive(Debug, Default)]
pub struct Grants(std::sync::Mutex<std::collections::HashMap<String, Weak<Grant>>>);

#[derive(Debug)]
pub struct Grant {
    key: String,
    pub track: i64,
    display: Option<CastMetadata>,
    video: std::sync::Mutex<Option<Arc<dyn Video>>>,
    store: Weak<Grants>,
    audio: std::sync::OnceLock<upnp::AudioOutput>,
    policy: std::sync::OnceLock<upnp::Policy>,
    fetched: AtomicU8,
    failure: std::sync::OnceLock<String>,
    file: std::sync::OnceLock<Arc<dyn AudioFile>>,
    preload: std::sync::OnceLock<bool>,
    program: std::sync::OnceLock<blend::Delivery>,
}

/// A Cast device can fetch only the artwork of the playing track. The
/// database ID stays with the host and never goes into a receiver URL.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct CastMetadata {
    pub artist: String,
    pub album: String,
    pub artwork_id: Option<i64>,
}

/// Only server-hosted Cast sessions can provide video. No encoder or HTTP
/// server dependency is required on the controlling clients.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum VideoMode {
    #[default]
    AudioOnly,
    ListeningRoom,
    Visualizer,
}

/// The encoder and resolution that actually produced the current video.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum VideoEncoder {
    Nvenc,
    Vaapi,
    Software,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct VideoOutput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<upnp::Delivery>,
    /// Chromecast HEVC and AAC over MPEG-DASH.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dash: bool,
    /// HLS with separate fragmented MP4 video and audio renditions.
    #[serde(
        default,
        rename = "hlsFmp4",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub hls_fmp4: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub encoder: VideoEncoder,
}

/// Keep the prepared representation alive while a receiver can request it.
/// No receiver-controlled query parameter can change the selected file.
pub trait AudioFile: std::fmt::Debug + Send + Sync {
    fn path(&self) -> &std::path::Path;
    fn mime(&self) -> &str;
    fn converted(&self) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    /// The video track, including audio for MPEG-TS.
    Video,
    /// Separate AAC track for fragmented MP4.
    Audio,
}

/// Stages observed on the HTTP host, without retaining media URLs.
#[derive(Clone, Copy, Debug)]
pub enum Fetch {
    Playlist = 1,
    Initialization = 2,
    Video = 4,
    Audio = 8,
}

pub trait Video: std::fmt::Debug + Send + Sync {
    fn output(&self) -> VideoOutput;
    fn mode(&self) -> VideoMode;
    fn duration_ms(&self) -> u64 {
        self.segments() * 3200
    }
    fn segments(&self) -> u64;
    fn playlist(&self) -> String;
    fn rendition(&self, _kind: SegmentKind) -> Option<String> {
        None
    }
    fn initialization(&self, _kind: SegmentKind) -> Option<&[u8]> {
        None
    }
    /// The fixed size every segment of a transport stream can be padded to, so
    /// that a receiver can treat the whole stream as a file.
    fn padded_segment(&self) -> Option<u64> {
        None
    }
    /// A more compatible stream for the same grant, when available.
    fn fallback(&self) -> Option<Arc<dyn Video>> {
        None
    }
    fn segment(
        &self,
        index: u64,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + '_>> {
        self.fragment(index, SegmentKind::Video)
    }
    fn fragment(
        &self,
        index: u64,
        kind: SegmentKind,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + '_>>;
}

impl Grants {
    /// # Errors
    /// Returns an error if secure randomness is unavailable.
    pub fn issue(self: &Arc<Self>, track: i64) -> Result<Arc<Grant>> {
        self.create(track, None, None, "")
    }

    /// Scope optional display resources to the same lifetime as the audio.
    /// # Errors
    /// Returns an error if secure randomness is unavailable.
    pub fn for_device(
        self: &Arc<Self>,
        track: i64,
        device: &Device,
        audio_mime: &str,
        mut metadata: CastMetadata,
        video: Option<Arc<dyn Video>>,
    ) -> Result<Arc<Grant>> {
        // A server-supplied ID must never select artwork from the device library.
        metadata.artwork_id = metadata
            .artwork_id
            .filter(|id| id.signum() == track.signum());
        let suffix = match device.protocol {
            Protocol::Upnp => upnp::audio_suffix(audio_mime),
            Protocol::Chromecast => "",
        };
        self.create(
            track,
            Some(metadata),
            video.filter(|_| !device.audio_only),
            suffix,
        )
    }

    fn create(
        self: &Arc<Self>,
        track: i64,
        display: Option<CastMetadata>,
        video: Option<Arc<dyn Video>>,
        suffix: &str,
    ) -> Result<Arc<Grant>> {
        use base64::Engine;
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        // Include the allowlisted suffix in the capability itself. The HTTP
        // hosts still match the whole key and never parse a file path.
        let mut key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        key.push_str(suffix);
        let grant = Arc::new(Grant {
            key: key.clone(),
            track,
            display,
            video: std::sync::Mutex::new(video),
            store: Arc::downgrade(self),
            audio: std::sync::OnceLock::new(),
            policy: std::sync::OnceLock::new(),
            fetched: AtomicU8::new(0),
            failure: std::sync::OnceLock::new(),
            file: std::sync::OnceLock::new(),
            preload: std::sync::OnceLock::new(),
            program: std::sync::OnceLock::new(),
        });
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key, Arc::downgrade(&grant));
        Ok(grant)
    }

    fn active(&self, key: &str) -> Option<Arc<Grant>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)?
            .upgrade()
    }

    pub fn lookup(&self, key: &str) -> Option<i64> {
        Some(self.active(key)?.track)
    }

    pub fn relay_profile(&self, key: &str) -> Option<(i64, upnp::Policy)> {
        let grant = self.active(key)?;
        Some((grant.track, grant.policy.get()?.clone()))
    }

    pub fn fetched(&self, key: &str, part: Fetch) {
        if let Some(grant) = self.active(key) {
            grant.fetched.fetch_or(part as u8, Ordering::Relaxed);
        }
    }

    /// The negotiated format, fixed across range requests for this grant.
    pub fn audio(&self, key: &str) -> Option<upnp::AudioOutput> {
        self.active(key)?.audio.get().cloned()
    }

    pub fn program(&self, key: &str) -> Option<blend::Delivery> {
        self.active(key)?.program.get().cloned()
    }

    pub fn file(&self, key: &str) -> Option<Arc<dyn AudioFile>> {
        self.active(key)?.file.get().cloned()
    }

    pub fn cover(&self, key: &str) -> Option<i64> {
        self.active(key)?.display.as_ref()?.artwork_id
    }

    pub fn video(&self, key: &str) -> Option<Arc<dyn Video>> {
        self.active(key)?.video().clone()
    }
}

impl Grant {
    /// Opaque identifier to bind a local file handle to this exact playback.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Keep the first cause when server preparation already had to step down.
    pub fn note_startup(&self, note: &'static str) {
        let _ = self.failure.set(note.into());
    }

    pub fn attach(
        &self,
        audio: Option<upnp::AudioOutput>,
        policy: upnp::Policy,
        file: Option<Arc<dyn AudioFile>>,
        preload: bool,
    ) {
        let _ = self.policy.set(policy);
        if let Some(output) = audio {
            let _ = self.audio.set(output);
        }
        if let Some(source) = file {
            let _ = self.file.set(source);
        }
        let _ = self.preload.set(preload);
    }

    fn video_failure(&self, reason: &str) {
        let Some(output) = self.video().as_ref().map(|v| v.output()) else {
            return;
        };
        let fetched = self.fetched.load(Ordering::Relaxed);
        let got = |part: Fetch| fetched & part as u8 != 0;
        let stage = if got(Fetch::Video) && got(Fetch::Audio) {
            "The receiver requested both video and audio."
        } else if got(Fetch::Video) {
            "The receiver requested video segments."
        } else if got(Fetch::Audio) {
            "The receiver requested only audio segments."
        } else if got(Fetch::Initialization) {
            "The receiver reached MP4 initialization but requested no segments."
        } else if got(Fetch::Playlist) {
            "The receiver requested only the playlist."
        } else {
            "No video request reached the server."
        };
        let format = if output.dash { "DASH" } else { "HLS" };
        let _ = self.failure.set(format!(
            "{}p{} {format} {reason}. {stage}",
            output.height, output.fps
        ));
    }

    fn audio_failure(&self) -> &'static str {
        if self.fetched.load(Ordering::Relaxed) & Fetch::Audio as u8 != 0 {
            "Sonos requested audio but did not start playback. Check the room and audio format."
        } else {
            "Sonos did not request the audio file. Check that the speaker can reach the playback host and port."
        }
    }
    fn video(&self) -> std::sync::MutexGuard<'_, Option<Arc<dyn Video>>> {
        self.video
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn video_mode(&self) -> Option<VideoMode> {
        self.video().as_ref().map(|video| video.mode())
    }

    pub fn url(&self, base: &str) -> String {
        format!("{}/cast/media/{}", base.trim_end_matches('/'), self.key)
    }
}
impl Drop for Grant {
    fn drop(&mut self) {
        if let Some(store) = self.store.upgrade() {
            store
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&self.key);
        }
    }
}

pub struct Media {
    pub live: bool,
    pub title: String,
    pub mime: String,
    pub url: String,
    pub duration_ms: u64,
    pub grant: Arc<Grant>,
}

impl Media {
    fn cast_url(&self) -> String {
        if let Some(video) = self.grant.video().as_ref() {
            let base = self.url.split('?').next().unwrap_or(&self.url);
            let output = video.output();
            let file = if output.dash {
                "manifest.mpd"
            } else if output.hls_fmp4 {
                "master.m3u8"
            } else {
                output.delivery.map_or("index.m3u8", upnp::Delivery::file)
            };
            format!("{base}/video/{file}")
        } else {
            self.url.clone()
        }
    }
}

impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Media")
            .field("title", &self.title)
            .field("mime", &self.mime)
            .finish_non_exhaustive()
    }
}

/// Only adjacent tracks can establish album playback. A Sonos format
/// retry keeps exactly the gain negotiated for the original load.
#[derive(Clone, Copy, Debug)]
pub enum GainContext {
    Queue([Option<i64>; 2]),
    Retry(Option<tonearm_core::loudness::AppliedGain>),
}

impl GainContext {
    fn at(queue: &[i64], index: usize, shuffle: bool) -> Self {
        let neighbor = |i: usize| {
            queue
                .get(i)
                .copied()
                .filter(|id| !shuffle && Some(id) != queue.get(index))
        };
        Self::Queue([index.checked_sub(1).and_then(neighbor), neighbor(index + 1)])
    }
}

/// The optional override prepares a new file for a failed automatic selection.
pub type MediaSource =
    Arc<dyn Fn(i64, &Device, Option<upnp::Policy>, GainContext) -> Result<Media> + Send + Sync>;

enum Transport {
    Upnp(Box<upnp::Renderer>),
    Cast(Box<chromecast::Connection>),
}

enum Observation {
    Next(u64),
    Playing(u64),
    Paused(u64),
    Loading,
    Finished,
    RetainedStop(u64),
    TransportStopped(u64),
    Stopped,
    Failed,
}

impl Transport {
    fn connect(device: &Device) -> Result<Self> {
        match device.protocol {
            Protocol::Upnp => {
                let (found, renderer) = upnp::Renderer::probe(&device.address)?;
                if found.id != device.id {
                    return Err("A different UPnP receiver is now at this address. Scan for the saved receiver again.".into());
                }
                Ok(Self::Upnp(Box::new(renderer)))
            }
            Protocol::Chromecast => {
                let (host, port) = cast_address(&device.address)?;
                Ok(Self::Cast(Box::new(chromecast::Connection::connect(
                    socket_address(&host, port)?,
                )?)))
            }
        }
    }
}

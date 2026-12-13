//! Shared LAN receiver discovery, transport and playback for both casting hosts.
mod check;
mod chromecast;
pub mod connect;
mod discovery;
pub mod representation;
mod session;
#[cfg(feature = "testing")]
pub mod testing;
mod upnp;

use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;
use utoipa::ToSchema;

pub use check::Availability;
pub use discovery::discover;
pub use session::{Command, Control, Host, Playback, Repeat, Snapshot, State};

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
    store: Weak<Grants>,
}

impl Grants {
    /// # Errors
    /// Returns an error if secure randomness is unavailable.
    pub fn issue(self: &Arc<Self>, track: i64) -> Result<Arc<Grant>> {
        use base64::Engine;
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let grant = Arc::new(Grant {
            key: key.clone(),
            track,
            store: Arc::downgrade(self),
        });
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key, Arc::downgrade(&grant));
        Ok(grant)
    }

    pub fn lookup(&self, key: &str) -> Option<i64> {
        let grant = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)?
            .upgrade()?;
        Some(grant.track)
    }
}

impl Grant {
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
    pub title: String,
    pub mime: String,
    pub url: String,
    pub duration_ms: u64,
    pub grant: Arc<Grant>,
}

impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Media")
            .field("title", &self.title)
            .field("mime", &self.mime)
            .finish_non_exhaustive()
    }
}

pub type MediaSource = Arc<dyn Fn(i64, &Device) -> Result<Media> + Send + Sync>;

enum Transport {
    Upnp(Box<upnp::Renderer>),
    Cast(Box<chromecast::Connection>),
}

enum Observation {
    Playing(u64),
    Paused(u64),
    Loading,
    Finished,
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

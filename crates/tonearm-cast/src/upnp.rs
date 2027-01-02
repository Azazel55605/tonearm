mod audio;
mod info;
pub(crate) use audio::audio_suffix;
pub use audio::{AudioOutput, Delivery, Format, Limits, Policy};
pub use info::{Room, RoomAction, UpnpInfo};
use roxmltree::{Document, Node};
use std::time::{Duration, Instant};
use url::Url;

use super::{Device, Media, Observation, Protocol, Result, TIMEOUT, http_url};

/// An Xbox takes three to four seconds to load a new position.
const SEEK_WAIT: Duration = Duration::from_secs(6);

struct Service {
    kind: String,
    url: Url,
    description: Option<Url>,
}
pub(super) struct Renderer {
    http: ureq::Agent,
    transport: Service,
    volume: Option<Service>,
    connection: Option<Service>,
    topology: Option<Service>,
    group: Option<Service>,
    model: Option<String>,
    uid: String,
    next: std::sync::OnceLock<bool>,
}

pub(super) fn child<'a>(node: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    node.children()
        .find(|c| c.tag_name().name() == tag)?
        .text()
        .map(str::trim)
}

fn value<'a>(doc: &'a Document<'_>, tag: &str) -> Option<&'a str> {
    doc.descendants()
        .find(|c| c.tag_name().name() == tag)?
        .text()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn seconds(value: &str) -> Option<u64> {
    let mut parts = value.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let s = Duration::try_from_secs_f64(parts.next()?.parse().ok()?).ok()?;
    h.checked_mul(3600)?
        .checked_add(m.checked_mul(60)?)?
        .checked_mul(1000)?
        .checked_add(u64::try_from(s.as_millis()).ok()?)
}

fn time(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

fn control_url(location: &Url, base: &Url, path: &str) -> Option<Url> {
    let candidate = http_url(base.join(path).ok()?.as_str()).ok()?;
    (candidate.host() == location.host()).then_some(candidate)
}

pub(super) fn fetch_description(location: &Url) -> Result<(ureq::Agent, String)> {
    #[allow(deprecated)] // Same TLS provider as the library client, including on Android.
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let http: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .proxy(None)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .unversioned_rustls_crypto_provider(provider)
                .build(),
        )
        .http_status_as_error(false)
        .build()
        .into();
    let mut res = http
        .get(location.as_str())
        .call()
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!(
            "Device description returned HTTP {}.",
            res.status()
        ));
    }
    let xml = res
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    Ok((http, xml))
}

impl Renderer {
    pub(super) fn is_sonos(&self) -> bool {
        self.uid.starts_with("RINCON_") || self.model.as_deref().is_some_and(audio::sonos_model)
    }

    pub(super) fn probe(address: &str) -> Result<(Device, Self)> {
        let location = http_url(address)?;
        let (http, xml) = fetch_description(&location)?;
        let doc = Document::parse(&xml).map_err(|_| "Invalid UPnP device description.")?;
        Self::from_description(http, &location, &doc)
    }

    pub(super) fn from_description(
        http: ureq::Agent,
        location: &Url,
        doc: &Document<'_>,
    ) -> Result<(Device, Self)> {
        let base = value(doc, "URLBase")
            .and_then(|v| http_url(v.trim()).ok())
            .unwrap_or_else(|| location.clone());
        for node in doc
            .descendants()
            .filter(|n| n.tag_name().name() == "device")
        {
            // Media servers can expose AVTransport for sending audio. Keep looking
            // for a renderer in the same root description (e.g. a Sonos ZonePlayer).
            if child(node, "deviceType")
                .is_some_and(|kind| kind.starts_with("urn:schemas-upnp-org:device:MediaServer:"))
            {
                continue;
            }
            let service = |name| info::find_service(node, location, &base, name);
            if let Some(transport) = service("AVTransport") {
                let id = child(node, "UDN").ok_or("Receiver did not provide a UPnP device ID.")?;
                let root = doc
                    .descendants()
                    .find(|n| n.has_tag_name("device"))
                    .unwrap_or(node);
                let topology = info::find_service(root, location, &base, "ZoneGroupTopology");
                let uid = child(root, "UDN")
                    .unwrap_or(id)
                    .trim_start_matches("uuid:")
                    .trim_end_matches("_MR")
                    .to_owned();
                let device = Device {
                    id: format!("upnp:{id}"),
                    name: child(root, "roomName")
                        .filter(|s| !s.is_empty())
                        .or_else(|| child(node, "friendlyName"))
                        .unwrap_or(id)
                        .to_owned(),
                    protocol: Protocol::Upnp,
                    audio_only: false,
                    address: location.to_string(),
                };
                return Ok((
                    device,
                    Self {
                        http,
                        transport,
                        volume: service("RenderingControl"),
                        connection: service("ConnectionManager"),
                        group: service("GroupRenderingControl"),
                        topology,
                        uid,
                        model: child(root, "modelName")
                            .or_else(|| child(node, "modelName"))
                            .map(str::to_owned),
                        next: std::sync::OnceLock::new(),
                    },
                ));
            }
        }
        Err("No UPnP AVTransport service was found at this address.".into())
    }

    fn call(&self, service: &Service, action: &str, args: &str) -> Result<String> {
        let kind = &service.kind;
        let instance = if matches!(action, "GetProtocolInfo" | "GetZoneGroupState") {
            ""
        } else {
            "<InstanceID>0</InstanceID>"
        };
        let xml = format!(
            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:{action} xmlns:u="{kind}">{instance}{args}</u:{action}></s:Body></s:Envelope>"#
        );
        let mut res = self
            .http
            .post(service.url.as_str())
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPAction", format!("\"{kind}#{action}\""))
            .send(xml.as_str())
            .map_err(|e| e.to_string())?;
        let status = res.status();
        let body = res
            .body_mut()
            .with_config()
            .limit(256 * 1024)
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let doc = Document::parse(&body)
            .map_err(|_| format!("{action} returned invalid XML (HTTP {status})."))?;
        if !status.is_success() || value(&doc, "errorCode").is_some() {
            return Err(format!(
                "Receiver rejected {action} ({}): {}.",
                value(&doc, "errorCode").unwrap_or(status.as_str()),
                value(&doc, "errorDescription").unwrap_or(status.as_str())
            ));
        }
        Ok(body)
    }

    fn metadata(media: &Media, next: bool) -> String {
        use std::fmt::Write as _;
        let url = escape(&media.cast_url());
        let video = media
            .grant
            .video()
            .as_ref()
            .and_then(|v| v.output().delivery);
        let class = if video.is_some() {
            "object.item.videoItem"
        } else if media.live {
            "object.item.audioItem.audioBroadcast"
        } else {
            "object.item.audioItem.musicTrack"
        };
        let mime = if let Some(format) = video {
            format.mime()
        } else {
            media.mime.as_str()
        };
        let mut tags = String::new();
        if let Some(detail) = &media.grant.display {
            if !detail.artist.is_empty() {
                let _ = write!(
                    tags,
                    "<upnp:artist>{}</upnp:artist><dc:creator>{}</dc:creator>",
                    escape(&detail.artist),
                    escape(&detail.artist)
                );
            }
            if !detail.album.is_empty() {
                let _ = write!(tags, "<upnp:album>{}</upnp:album>", escape(&detail.album));
            }
            if detail.artwork_id.is_some() {
                let base = media.url.split('?').next().unwrap_or(&media.url);
                let _ = write!(
                    tags,
                    "<upnp:albumArtURI>{}/cover</upnp:albumArtURI>",
                    escape(base)
                );
            }
        }
        let mut attributes = String::new();
        if let Some(audio) = media.grant.audio.get().filter(|_| video.is_none()) {
            if let Some(rate) = audio.sample_rate {
                let _ = write!(attributes, r#" sampleFrequency="{rate}""#);
            }
            if let Some(bits) = audio.bit_depth {
                let _ = write!(attributes, r#" bitsPerSample="{bits}""#);
            }
            if let Some(channels) = audio.channels {
                let _ = write!(attributes, r#" nrAudioChannels="{channels}""#);
            }
        }
        let duration = if media.live {
            String::new()
        } else {
            format!(r#" duration="{}""#, time(media.duration_ms))
        };
        let metadata = format!(
            r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/"><item id="1" parentID="0" restricted="1"><dc:title>{}</dc:title>{tags}<upnp:class>{class}</upnp:class><res protocolInfo="http-get:*:{}:*"{duration}{attributes}>{url}</res></item></DIDL-Lite>"#,
            escape(&media.title),
            escape(mime)
        );
        let which = if next { "Next" } else { "Current" };
        format!(
            "<{which}URI>{url}</{which}URI><{which}URIMetaData>{}</{which}URIMetaData>",
            escape(&metadata)
        )
    }

    pub(super) fn set_next(&self, media: Option<&Media>) -> Result<()> {
        let args = media.map_or_else(
            || "<NextURI/><NextURIMetaData/>".to_owned(),
            |m| Self::metadata(m, true),
        );
        self.call(&self.transport, "SetNextAVTransportURI", &args)
            .map(|_| ())
    }

    pub(super) fn load(&self, media: &Media) -> Result<()> {
        match self.start(media, false) {
            Err(_) if media.grant.video_mode().is_some() => self.retry_audio(media),
            result => result,
        }
    }

    pub(super) fn retry_audio(&self, media: &Media) -> Result<()> {
        media.grant.video().take();
        self.start(media, false)
    }

    pub(super) fn start(&self, media: &Media, bare_uri: bool) -> Result<()> {
        // On the compatibility retry let Sonos inspect the WAV directly,
        // even if it rejected the original DIDL metadata.
        let args = if bare_uri {
            format!(
                "<CurrentURI>{}</CurrentURI><CurrentURIMetaData/>",
                escape(&media.cast_url())
            )
        } else {
            Self::metadata(media, false)
        };
        if let Err(error) = self.call(&self.transport, "SetAVTransportURI", &args) {
            // Some AVTransport state machines require STOPPED before a new URI.
            if !error.contains("(701)") {
                return Err(error);
            }
            self.control("Stop")?;
            self.call(&self.transport, "SetAVTransportURI", &args)?;
        }
        self.control("Play")
    }

    pub(super) fn control(&self, action: &str) -> Result<()> {
        self.call(
            &self.transport,
            action,
            if action == "Play" {
                "<Speed>1</Speed>"
            } else {
                ""
            },
        )?;
        Ok(())
    }

    pub(super) fn seek(&self, ms: u64) -> Result<()> {
        let mut target = time(ms);
        if self.is_sonos() {
            target.truncate(target.len() - 4);
        }
        let args = format!("<Unit>REL_TIME</Unit><Target>{target}</Target>");
        // A receiver can refuse to seek while it still loads the last position.
        // Wait for that, so that scrubbing ends where it was released.
        let deadline = Instant::now() + SEEK_WAIT;
        while let Err(error) = self.call(&self.transport, "Seek", &args) {
            if Instant::now() >= deadline || self.transport_state()? != "TRANSITIONING" {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Ok(())
    }

    pub(super) fn set_volume(&self, level: u8) -> Result<()> {
        let volume = self
            .volume
            .as_ref()
            .ok_or("This receiver does not expose a volume control.")?;
        self.call(
            volume,
            "SetVolume",
            &format!("<Channel>Master</Channel><DesiredVolume>{level}</DesiredVolume>"),
        )?;
        Ok(())
    }

    /// `CurrentTransportState`, e.g. `PLAYING` or `STOPPED`.
    pub(super) fn transport_state(&self) -> Result<String> {
        let state = self.call(&self.transport, "GetTransportInfo", "")?;
        let state = Document::parse(&state).map_err(|e| e.to_string())?;
        Ok(value(&state, "CurrentTransportState")
            .unwrap_or_default()
            .to_owned())
    }

    pub(super) fn observe(&self, url: &str, next: Option<&str>) -> Result<Observation> {
        let state = self.call(&self.transport, "GetTransportInfo", "")?;
        let state = Document::parse(&state).map_err(|e| e.to_string())?;
        let failed = value(&state, "CurrentTransportStatus") == Some("ERROR_OCCURRED");
        let state =
            value(&state, "CurrentTransportState").ok_or("Missing receiver playback state.")?;
        if matches!(state, "TRANSITIONING" | "NO_MEDIA_PRESENT") {
            return Ok(if state == "TRANSITIONING" {
                Observation::Loading
            } else {
                Observation::TransportStopped(0)
            });
        }
        let pos = self.call(&self.transport, "GetPositionInfo", "")?;
        let pos = Document::parse(&pos).map_err(|e| e.to_string())?;
        let ms = value(&pos, "RelTime").and_then(seconds).unwrap_or_default();
        if let Some(expected) = next
            && value(&pos, "TrackURI") == Some(expected)
            && state == "PLAYING"
        {
            return Ok(Observation::Next(ms));
        }
        if value(&pos, "TrackURI")
            .is_some_and(|uri| !uri.is_empty() && uri != "NOT_IMPLEMENTED" && uri != url)
        {
            return Ok(Observation::Stopped);
        }
        if failed {
            return Ok(if value(&pos, "TrackURI") == Some(url) {
                Observation::Failed
            } else {
                Observation::Stopped
            });
        }
        match state {
            "PLAYING" => Ok(Observation::Playing(ms)),
            "PAUSED_PLAYBACK" => Ok(Observation::Paused(ms)),
            "STOPPED" if value(&pos, "TrackURI") == Some(url) => Ok(Observation::RetainedStop(ms)),
            "STOPPED" => Ok(Observation::TransportStopped(ms)),
            _ => Ok(Observation::Stopped),
        }
    }
}

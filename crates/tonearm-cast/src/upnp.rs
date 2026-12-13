use roxmltree::{Document, Node};
use url::Url;

use super::{Device, Media, Observation, Protocol, Result, TIMEOUT, http_url};

struct Service {
    kind: String,
    url: Url,
}
pub(super) struct Renderer {
    http: ureq::Agent,
    transport: Service,
    volume: Option<Service>,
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
use std::time::Duration;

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
            let services = node
                .children()
                .find(|n| n.tag_name().name() == "serviceList");
            let service = |name: &str| -> Option<Service> {
                let prefix = format!("urn:schemas-upnp-org:service:{name}:");
                services?.children().find_map(|s| {
                    let kind = child(s, "serviceType")?;
                    kind.strip_prefix(&prefix)?.parse::<u16>().ok()?;
                    Some(Service {
                        kind: kind.into(),
                        url: control_url(location, &base, child(s, "controlURL")?)?,
                    })
                })
            };
            if let Some(transport) = service("AVTransport") {
                let id = child(node, "UDN").ok_or("Receiver did not provide a UPnP device ID.")?;
                let device = Device {
                    id: format!("upnp:{id}"),
                    name: child(node, "friendlyName").unwrap_or(id).to_owned(),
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
                    },
                ));
            }
        }
        Err("No UPnP AVTransport service was found at this address.".into())
    }

    fn call(&self, service: &Service, action: &str, args: &str) -> Result<String> {
        let kind = &service.kind;
        let xml = format!(
            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:{action} xmlns:u="{kind}"><InstanceID>0</InstanceID>{args}</u:{action}></s:Body></s:Envelope>"#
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

    pub(super) fn load(&self, media: &Media) -> Result<()> {
        let url = escape(&media.url);
        let metadata = format!(
            r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/"><item id="1" parentID="0" restricted="1"><dc:title>{}</dc:title><upnp:class>object.item.audioItem.musicTrack</upnp:class><res protocolInfo="http-get:*:{}:*" duration="{}">{url}</res></item></DIDL-Lite>"#,
            escape(&media.title),
            escape(&media.mime),
            time(media.duration_ms)
        );
        let args = format!(
            "<CurrentURI>{url}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>",
            escape(&metadata)
        );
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
        self.call(
            &self.transport,
            "Seek",
            &format!("<Unit>REL_TIME</Unit><Target>{}</Target>", time(ms)),
        )?;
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

    pub(super) fn observe(&self, url: &str) -> Result<Observation> {
        let state = self.call(&self.transport, "GetTransportInfo", "")?;
        let state = Document::parse(&state).map_err(|e| e.to_string())?;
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
        if value(&pos, "TrackURI")
            .is_some_and(|uri| !uri.is_empty() && uri != "NOT_IMPLEMENTED" && uri != url)
        {
            return Ok(Observation::Stopped);
        }
        let ms = value(&pos, "RelTime").and_then(seconds).unwrap_or_default();
        match state {
            "PLAYING" => Ok(Observation::Playing(ms)),
            "PAUSED_PLAYBACK" => Ok(Observation::Paused(ms)),
            "STOPPED" => Ok(Observation::TransportStopped(ms)),
            _ => Ok(Observation::Stopped),
        }
    }
}

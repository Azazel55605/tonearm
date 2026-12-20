//! Optional UPnP services. Keep a plain AVTransport usable if a service is
//! absent or returns incomplete data. Never follow URLs from zone topology.
use roxmltree::{Document, Node};
use serde::{Deserialize, Serialize};
use url::Url;
use utoipa::ToSchema;

use super::{Renderer, Service, child, control_url, escape, value};
use crate::{Device, Protocol, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpnpInfo {
    pub model: Option<String>,
    pub audio: Vec<String>,
    /// Only use explicit channel counts for WAVE PCM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wav_channels: Option<u8>,
    pub video: Vec<String>,
    pub hevc: bool,
    pub next_uri: bool,
    pub volume: Option<u8>,
    pub muted: Option<bool>,
    pub sonos: Option<Room>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub id: String,
    pub name: String,
    pub coordinator: String,
    pub members: Vec<String>,
    pub group_volume: Option<u8>,
    pub group_muted: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum RoomAction {
    Volume { level: u8 },
    Mute { muted: bool },
    GroupVolume { level: u8 },
    GroupMute { muted: bool },
    Join { coordinator: String },
    Leave,
}

pub(super) fn find_service(
    node: Node<'_, '_>,
    location: &Url,
    base: &Url,
    name: &str,
) -> Option<Service> {
    let services = node
        .children()
        .find(|n| n.tag_name().name() == "serviceList")?;
    let prefix = format!("urn:schemas-upnp-org:service:{name}:");
    services.children().find_map(|s| {
        let kind = child(s, "serviceType")?;
        kind.strip_prefix(&prefix)?.parse::<u16>().ok()?;
        Some(Service {
            kind: kind.into(),
            url: control_url(location, base, child(s, "controlURL")?)?,
            description: child(s, "SCPDURL").and_then(|path| control_url(location, base, path)),
        })
    })
}

fn protocols(sinks: &str, info: &mut UpnpInfo) {
    for entry in sinks.split(',') {
        let mut fields = entry.trim().splitn(4, ':');
        if !fields
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("http-get"))
        {
            continue;
        }
        let Some(format) = fields.nth(1) else {
            continue;
        };
        let mut parts = format.split(';');
        let mime = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        if mime.len() > 80 {
            continue;
        }
        let formats = if mime.starts_with("audio/") || mime == "application/ogg" {
            // A bare audio/wav or multichannel support on a compressed
            // codec does not imply support for six-channel PCM in WAV.
            if matches!(mime.as_str(), "audio/wav" | "audio/x-wav" | "audio/wave") {
                for part in parts {
                    if let Some((key, value)) = part.split_once('=')
                        && key.trim().eq_ignore_ascii_case("channels")
                        && let Ok(count @ (2 | 6 | 8)) = value.trim().parse::<u8>()
                    {
                        info.wav_channels = info.wav_channels.max(Some(count));
                    }
                }
            }
            &mut info.audio
        } else if mime.starts_with("video/") {
            let profile = fields.next().unwrap_or("").to_ascii_uppercase();
            info.hevc |=
                mime.contains("hevc") || profile.contains("HEVC") || profile.contains("H265");
            &mut info.video
        } else {
            continue;
        };
        if formats.len() < 100 && !formats.contains(&mime) {
            formats.push(mime);
        }
    }
}

#[test]
fn only_explicit_surround_wav_survives_the_relay_profile() {
    let mut info = UpnpInfo::default();
    protocols(
        "http-get:*:audio/wav:*,http-get:*:audio/L16;channels=6:*,http-get:*:audio/flac;channels=6:*,http-get:*:audio/wave;channels=2:*",
        &mut info,
    );
    assert_eq!(info.policy(super::Limits::default()).wav_channels(), 2);
    protocols("http-get:*:audio/x-wav;rate=48000; CHANNELS=6:*", &mut info);
    let policy = info.policy(super::Limits::default());
    assert_eq!(policy.wav_channels(), 6);
    assert!(policy.query().contains("wavChannels=6"));
    protocols(
        "http-get:*:audio/wav;channels=8:*,http-get:*:audio/wav;channels=6:*",
        &mut info,
    );
    assert_eq!(info.policy(super::Limits::default()).wav_channels(), 8);
    assert!(
        info.policy(super::Limits::default())
            .query()
            .contains("wavChannels=8")
    );
    assert_eq!(
        info.policy(super::Limits {
            max_channels: Some(6),
            ..Default::default()
        })
        .wav_channels(),
        6
    );
    info.model = Some("Sonos".into());
    let policy = info.policy(super::Limits::default());
    assert_eq!(policy.wav_channels(), 2);
    assert!(!policy.query().contains("wavChannels"));
}

impl Device {
    pub(crate) fn renderer(&self) -> Result<Renderer> {
        if self.protocol != Protocol::Upnp {
            return Err("Choose a UPnP receiver.".into());
        }
        let (found, renderer) = Renderer::probe(&self.address)?;
        if found.id != self.id {
            return Err("The receiver at this address changed. Scan again.".into());
        }
        Ok(renderer)
    }

    /// # Errors
    /// Fails if the saved receiver is unreachable or has changed identity.
    pub fn upnp_info(&self) -> Result<UpnpInfo> {
        Ok(self.renderer()?.info())
    }

    /// # Errors
    /// Returns the receiver's error on unsupported or stale group changes.
    pub fn room_action(&self, action: &RoomAction) -> Result<()> {
        self.renderer()?.change_room(action)
    }
}

impl Renderer {
    pub(crate) fn info(&self) -> UpnpInfo {
        let mut info = UpnpInfo {
            model: self.model.clone(),
            next_uri: self.supports_next(),
            volume: self.level(false),
            muted: self.muted(false),
            sonos: self.room().ok(),
            ..UpnpInfo::default()
        };
        if let Some(svc) = &self.connection
            && let Some(sinks) = self.read(svc, "GetProtocolInfo", "", "Sink")
        {
            protocols(&sinks, &mut info);
        }
        info
    }
    fn read(&self, svc: &Service, action: &str, args: &str, field: &str) -> Option<String> {
        let xml = self.call(svc, action, args).ok()?;
        let doc = Document::parse(&xml).ok()?;
        Some(value(&doc, field)?.trim().to_owned())
    }
    pub(crate) fn supports_next(&self) -> bool {
        *self.next.get_or_init(|| {
            self.transport
                .description
                .as_ref()
                .and_then(|url| super::fetch_description(url).ok())
                .is_some_and(|(_, xml)| {
                    Document::parse(&xml).is_ok_and(|doc| {
                        doc.descendants().any(|node| {
                            node.has_tag_name("action")
                                && child(node, "name") == Some("SetNextAVTransportURI")
                        })
                    })
                })
        })
    }
    pub(crate) fn level(&self, group: bool) -> Option<u8> {
        let n = if group {
            self.read(self.group.as_ref()?, "GetGroupVolume", "", "CurrentVolume")?
        } else {
            self.read(
                self.volume.as_ref()?,
                "GetVolume",
                "<Channel>Master</Channel>",
                "CurrentVolume",
            )?
        };
        n.parse().ok().filter(|n| *n <= 100)
    }
    pub(crate) fn muted(&self, group: bool) -> Option<bool> {
        let m = if group {
            self.read(self.group.as_ref()?, "GetGroupMute", "", "CurrentMute")?
        } else {
            self.read(
                self.volume.as_ref()?,
                "GetMute",
                "<Channel>Master</Channel>",
                "CurrentMute",
            )?
        };
        match m.as_str() {
            "1" | "true" => Some(true),
            "0" | "false" => Some(false),
            _ => None,
        }
    }

    fn topology(&self) -> Result<String> {
        self.topology
            .as_ref()
            .and_then(|svc| self.read(svc, "GetZoneGroupState", "", "ZoneGroupState"))
            .ok_or_else(|| "This receiver did not report Sonos rooms.".into())
    }
    fn current_room(&self) -> Result<Room> {
        let xml = self.topology()?;
        let doc = Document::parse(&xml).map_err(|e| e.to_string())?;
        room(&doc, &self.uid).ok_or_else(|| "This Sonos room is unavailable.".into())
    }

    pub(super) fn room(&self) -> Result<Room> {
        let mut room = self.current_room()?;
        if room.id == room.coordinator && room.members.len() > 1 {
            room.group_volume = self.level(true);
            room.group_muted = self.muted(true);
        }
        Ok(room)
    }

    pub(crate) fn group_output(&self) -> Result<bool> {
        if self.group.is_none() || self.topology.is_none() {
            return Ok(false);
        }
        let room = self.current_room()?;
        if room.coordinator != room.id {
            return Err("Choose the current group coordinator.".into());
        }
        Ok(room.members.len() > 1)
    }

    pub(crate) fn change_room(&self, action: &RoomAction) -> Result<()> {
        match *action {
            RoomAction::Volume { level } | RoomAction::GroupVolume { level } if level > 100 => {
                return Err("Volume must be between 0 and 100.".into());
            }
            RoomAction::Volume { level } => return self.set_volume(level),
            RoomAction::Mute { muted } => {
                let volume = self.volume.as_ref().ok_or("No receiver volume service.")?;
                self.call(
                    volume,
                    "SetMute",
                    &format!(
                        "<Channel>Master</Channel><DesiredMute>{}</DesiredMute>",
                        u8::from(muted)
                    ),
                )?;
            }
            RoomAction::GroupVolume { .. } | RoomAction::GroupMute { .. } => {
                if !self.group_output()? {
                    return Err("Choose the current group coordinator.".into());
                }
                let svc = self
                    .group
                    .as_ref()
                    .ok_or("No Sonos group volume service.")?;
                if let RoomAction::GroupVolume { level } = action {
                    self.call(svc, "SnapshotGroupVolume", "")?;
                    self.call(
                        svc,
                        "SetGroupVolume",
                        &format!("<DesiredVolume>{level}</DesiredVolume>"),
                    )?;
                } else if let RoomAction::GroupMute { muted } = action {
                    self.call(
                        svc,
                        "SetGroupMute",
                        &format!("<DesiredMute>{}</DesiredMute>", u8::from(*muted)),
                    )?;
                }
            }
            RoomAction::Join { ref coordinator } => {
                let xml = self.topology()?;
                let doc = Document::parse(&xml).map_err(|e| e.to_string())?;
                let current = room(&doc, &self.uid).ok_or("This Sonos room is unavailable.")?;
                if current.members.len() != 1
                    || coordinator == &self.uid
                    || room(&doc, coordinator).is_none_or(|r| r.coordinator != *coordinator)
                {
                    return Err(
                        "Choose a standalone room and a group in the same Sonos system.".into(),
                    );
                }
                self.call(
                    &self.transport,
                    "SetAVTransportURI",
                    &format!(
                        "<CurrentURI>x-rincon:{}</CurrentURI><CurrentURIMetaData/>",
                        escape(coordinator)
                    ),
                )?;
            }
            RoomAction::Leave => {
                let room = self.room()?;
                if room.id == room.coordinator {
                    return Err("Ungroup individual rooms from the coordinator.".into());
                }
                self.call(&self.transport, "BecomeCoordinatorOfStandaloneGroup", "")?;
            }
        }
        Ok(())
    }
}

fn room(doc: &Document<'_>, id: &str) -> Option<Room> {
    let member = doc.descendants().find(|n| {
        n.has_tag_name("ZoneGroupMember")
            && n.attribute("UUID") == Some(id)
            && n.attribute("Invisible") != Some("1")
    })?;
    let group = member.parent().filter(|n| n.has_tag_name("ZoneGroup"))?;
    let members = group
        .children()
        .filter(|n| n.has_tag_name("ZoneGroupMember") && n.attribute("Invisible") != Some("1"))
        .filter_map(|n| n.attribute("ZoneName").map(str::to_owned))
        .collect();
    Some(Room {
        name: member.attribute("ZoneName")?.into(),
        id: id.into(),
        coordinator: group.attribute("Coordinator")?.into(),
        members,
        group_volume: None,
        group_muted: None,
    })
}

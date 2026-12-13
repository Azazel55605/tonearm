//! Whether a receiver can be reached and whether something else is playing on it.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use super::{Device, Protocol, Result, cast_address, chromecast, socket_address, upnp};

/// What a check found. Whether a Tonearm session is playing is known to the
/// host that owns the session, not to the receiver, so it isn't reported here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Availability {
    /// Reachable and idle.
    Available,
    /// Reachable, but another app or sender is using it.
    Busy,
    /// Did not answer.
    Offline,
}

impl Device {
    /// Probe availability and optional UPnP services on one connection.
    /// A receiver with incomplete service descriptions can still play audio.
    pub fn inspect(&self) -> (Availability, Option<upnp::UpnpInfo>) {
        if self.protocol == Protocol::Chromecast {
            return (self.check(), None);
        }
        let Ok(renderer) = self.renderer() else {
            return (Availability::Offline, None);
        };
        let state = renderer.transport_state();
        let info = renderer.info();
        let found = match state {
            Ok(state) => transport_availability(&state),
            // Sonos members can reject transport queries while grouped.
            Err(_) if info.sonos.as_ref().is_some_and(|r| r.id != r.coordinator) => {
                Availability::Busy
            }
            Err(_) => Availability::Offline,
        };
        (found, Some(info))
    }

    /// Checks the receiver. Blocks for up to a few seconds; run it off the async runtime.
    #[must_use]
    pub fn check(&self) -> Availability {
        let found = match self.protocol {
            Protocol::Upnp => upnp_state(&self.address),
            Protocol::Chromecast => cast_status(&self.address),
        };
        found.unwrap_or(Availability::Offline)
    }
}

fn upnp_state(address: &str) -> Result<Availability> {
    let (_, renderer) = upnp::Renderer::probe(address)?;
    Ok(transport_availability(&renderer.transport_state()?))
}

fn cast_status(address: &str) -> Result<Availability> {
    let (host, port) = cast_address(address)?;
    let mut connection = chromecast::Connection::connect(socket_address(&host, port)?)?;
    Ok(cast_availability(&connection.receiver_status()?))
}

/// UPnP `CurrentTransportState`: playing, paused or loading means something holds it.
fn transport_availability(state: &str) -> Availability {
    match state {
        "PLAYING" | "PAUSED_PLAYBACK" | "TRANSITIONING" => Availability::Busy,
        _ => Availability::Available,
    }
}

/// Google Cast `RECEIVER_STATUS`: free when no application runs, or only the idle screen.
fn cast_availability(status: &Value) -> Availability {
    let busy = status["status"]["applications"]
        .as_array()
        .is_some_and(|apps| apps.iter().any(|app| app["isIdleScreen"] != true));
    if busy {
        Availability::Busy
    } else {
        Availability::Available
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transport_states() {
        assert_eq!(transport_availability("STOPPED"), Availability::Available);
        assert_eq!(
            transport_availability("NO_MEDIA_PRESENT"),
            Availability::Available
        );
        assert_eq!(transport_availability("PLAYING"), Availability::Busy);
        assert_eq!(
            transport_availability("PAUSED_PLAYBACK"),
            Availability::Busy
        );
    }

    #[test]
    fn cast_applications() {
        let free = json!({"status": {"applications": []}});
        let idle =
            json!({"status": {"applications": [{"appId": "E8C28D3C", "isIdleScreen": true}]}});
        let other =
            json!({"status": {"applications": [{"appId": "233637DE", "isIdleScreen": false}]}});
        let none = json!({"status": {}});
        assert_eq!(cast_availability(&free), Availability::Available);
        assert_eq!(cast_availability(&idle), Availability::Available);
        assert_eq!(cast_availability(&none), Availability::Available);
        assert_eq!(cast_availability(&other), Availability::Busy);
    }

    #[test]
    fn unreachable_receivers_are_offline() {
        // Nothing listens on port 9 (discard) on loopback in test environments.
        let device = |protocol, address: &str| Device {
            id: "x".into(),
            name: "x".into(),
            protocol,
            audio_only: false,
            address: address.into(),
        };
        assert_eq!(
            device(Protocol::Upnp, "http://127.0.0.1:9/device.xml").check(),
            Availability::Offline
        );
        assert_eq!(
            device(Protocol::Chromecast, "127.0.0.1:9").check(),
            Availability::Offline
        );
    }

    #[cfg(feature = "testing")]
    #[tokio::test(flavor = "multi_thread")]
    async fn upnp_renderer_free_then_busy() {
        let renderer = crate::testing::Renderer::start().await;
        let device = renderer.device.clone();
        let check = |d: Device| tokio::task::spawn_blocking(move || d.check());
        assert_eq!(
            check(device.clone()).await.unwrap(),
            Availability::Available
        );
        renderer.set_state("PLAYING");
        assert_eq!(check(device).await.unwrap(), Availability::Busy);
    }
}

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent};
use roxmltree::Document;
use url::Url;

use super::{CAST_PORT, Device, Protocol, Result, chromecast, http_url, socket_address, upnp};

const CAST: &str = "_googlecast._tcp.local.";
const WINDOW: Duration = Duration::from_secs(3);
const DIAL_SERVICE: &str = "urn:dial-multiscreen-org:service:dial";
const DIAL_DEVICE: &str = "urn:dial-multiscreen-org:device:dial";
const DIAL_STATUS_TIMEOUT: Duration = Duration::from_millis(1500);

fn cast_uuid(raw: &str) -> Option<String> {
    let uuid = uuid::Uuid::try_parse(raw).ok()?;
    Some(format!("cast:{}", uuid.simple()))
}

fn cast_device(info: &mdns_sd::ResolvedService) -> Option<Device> {
    let ip = info
        .get_addresses()
        .iter()
        .map(mdns_sd::ScopedIp::to_ip_addr)
        .min_by_key(|ip| !ip.is_ipv4())?;
    let addr = SocketAddr::new(ip, info.get_port());
    Some(Device {
        id: info
            .get_property_val_str("id")
            .filter(|id| !id.is_empty())
            .map_or_else(
                || format!("cast@{addr}"),
                |id| cast_uuid(id).unwrap_or_else(|| format!("cast:{id}")),
            ),
        name: info
            .get_property_val_str("fn")
            .unwrap_or(info.get_hostname())
            .to_owned(),
        protocol: Protocol::Chromecast,
        address: addr.to_string(),
        // Cast 'ca' capability bits: video out = 1, audio out = 4.
        audio_only: info
            .get_property_val_str("ca")
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|bits| bits & 5 == 4),
    })
}

fn chromecasts() -> Result<Vec<Device>> {
    let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
    let result = (|| {
        let events = daemon.browse(CAST).map_err(|e| e.to_string())?;
        let until = Instant::now() + WINDOW;
        let mut devices = Vec::new();
        while let Ok(event) = events.recv_deadline(until) {
            if let ServiceEvent::ServiceResolved(info) = event
                && let Some(device) = cast_device(&info)
            {
                devices.push(device);
            }
            if Instant::now() >= until || devices.len() >= 64 {
                break;
            }
        }
        Ok(devices)
    })();
    let _ = daemon.shutdown();
    result
}

const SSDP_MULTICAST: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
const RECEIVER_TYPES: [&str; 4] = [
    "urn:schemas-upnp-org:device:MediaRenderer",
    "urn:schemas-upnp-org:device:ZonePlayer",
    "urn:schemas-upnp-org:service:AVTransport",
    DIAL_SERVICE,
];
const RETRY_AFTER: Duration = Duration::from_millis(650);
const MAX_LOCATIONS: usize = 32;

fn send_searches(socket: &UdpSocket, to: SocketAddrV4, broad_target: &str) -> std::io::Result<()> {
    let send = |target: &str| {
        let query = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_MULTICAST}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {target}\r\n\r\n"
        );
        socket.send_to(query.as_bytes(), to)
    };
    for kind in RECEIVER_TYPES {
        send(&format!("{kind}:1"))?;
    }
    send(broad_target)?;
    Ok(())
}

fn search_socket(ip: Ipv4Addr, to: SocketAddrV4) -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind((ip, 0))?;
    socket2::SockRef::from(&socket).set_multicast_if_v4(&ip)?;
    socket.set_nonblocking(true)?;
    send_searches(&socket, to, "upnp:rootdevice")?;
    Ok(socket)
}

fn location(reply: &[u8]) -> Option<(Url, bool)> {
    let mut lines = std::str::from_utf8(reply).ok()?.lines();
    let mut status = lines.next()?.split_ascii_whitespace();
    if !matches!(status.next()?, "HTTP/1.0" | "HTTP/1.1") || status.next()? != "200" {
        return None;
    }
    let mut url = None;
    let mut receiver = false;
    for (name, value) in lines
        .take_while(|line| !line.is_empty())
        .filter_map(|l| l.split_once(':'))
    {
        if name.trim().eq_ignore_ascii_case("location") {
            url = http_url(value).ok();
        } else if name.trim().eq_ignore_ascii_case("st")
            && let Some((kind, _version)) = value.trim().rsplit_once(':')
        {
            receiver = RECEIVER_TYPES
                .iter()
                .any(|ty| kind.eq_ignore_ascii_case(ty));
        }
    }
    Some((url?, receiver))
}

fn probe_dial(doc: &Document<'_>, addr: SocketAddr, mdns: &[Device]) -> Option<Device> {
    let matches_type = |value: &str, kind: &str| {
        value
            .rsplit_once(':')
            .is_some_and(|(ty, _)| ty.eq_ignore_ascii_case(kind))
    };
    let node = doc
        .descendants()
        .filter(|n| n.has_tag_name("device"))
        .find(|node| {
            upnp::child(*node, "deviceType").is_some_and(|ty| matches_type(ty, DIAL_DEVICE))
                || node
                    .children()
                    .filter(|n| n.has_tag_name("serviceList"))
                    .flat_map(|list| list.children().filter(|n| n.has_tag_name("service")))
                    .filter_map(|s| upnp::child(s, "serviceType"))
                    .any(|ty| matches_type(ty, DIAL_SERVICE))
        })?;
    let id = upnp::child(node, "UDN")
        .and_then(|udn| udn.split_once(':'))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("uuid"))
        .and_then(|(_, id)| cast_uuid(id))
        .unwrap_or_else(|| format!("cast@{addr}"));
    let address = addr.to_string();
    if mdns.iter().any(|d| d.id == id || d.address == address) {
        return None;
    }
    // DIAL is also advertised by TVs with no Cast support. Confirm the sender
    // speaks Cast before listing it. A status request leaves playback alone.
    chromecast::Connection::connect_timeout(addr, DIAL_STATUS_TIMEOUT)
        .and_then(|mut connection| connection.receiver_status())
        .ok()?;
    let name = ["friendlyName", "modelName"]
        .into_iter()
        .filter_map(|tag| upnp::child(node, tag))
        .find(|value| !value.is_empty());
    Some(Device {
        id,
        name: name.map_or_else(|| addr.ip().to_string(), str::to_owned),
        protocol: Protocol::Chromecast,
        address,
        audio_only: false,
    })
}

fn probe_location(url: &Url, sender: IpAddr, mdns: &[Device]) -> Result<Vec<Device>> {
    // A reply may only advertise a description on its own host. Resolve names
    // once per candidate, off the UDP receive loop.
    let addr = socket_address(
        url.host_str().ok_or("Missing description host.")?,
        url.port_or_known_default()
            .ok_or("Missing description port.")?,
    )?;
    if addr.ip() != sender {
        return Err("The description host differs from its SSDP sender.".into());
    }
    let (http, xml) = upnp::fetch_description(url)?;
    let doc = Document::parse(&xml).map_err(|e| e.to_string())?;
    let mut devices = Vec::new();
    if let Ok((renderer, _)) = upnp::Renderer::from_description(http, url, &doc) {
        devices.push(renderer);
    }
    if let Some(receiver) = probe_dial(&doc, SocketAddr::new(sender, CAST_PORT), mdns) {
        devices.push(receiver);
    }
    Ok(devices)
}

fn ssdp() -> Result<Vec<(Url, IpAddr)>> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    let mut sockets: Vec<_> = interfaces
        .into_iter()
        .filter(|i| i.is_oper_up() && !i.is_loopback())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) => search_socket(ip, SSDP_MULTICAST).ok(),
            IpAddr::V6(_) => None,
        })
        .collect();
    if sockets.is_empty() {
        sockets
            .push(search_socket(Ipv4Addr::UNSPECIFIED, SSDP_MULTICAST).map_err(|e| e.to_string())?);
    }
    Ok(read_ssdp(&sockets, SSDP_MULTICAST, WINDOW))
}

fn read_ssdp(sockets: &[UdpSocket], to: SocketAddrV4, window: Duration) -> Vec<(Url, IpAddr)> {
    let start = Instant::now();
    let mut retried = false;
    let mut receivers = BTreeSet::new();
    let mut other_devices = BTreeSet::new();
    let mut buf = [0; 8192];
    while start.elapsed() < window {
        if !retried && start.elapsed() >= RETRY_AFTER {
            for socket in sockets {
                let _ = send_searches(socket, to, "ssdp:all");
            }
            retried = true;
        }
        for socket in sockets {
            for _ in 0..32 {
                let Ok((size, peer)) = socket.recv_from(&mut buf) else {
                    break;
                };
                if let Some((url, receiver)) = location(&buf[..size]) {
                    let candidates = if receiver {
                        &mut receivers
                    } else {
                        &mut other_devices
                    };
                    if candidates.len() < MAX_LOCATIONS {
                        candidates.insert((url, peer.ip()));
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    // A busy network can advertise many unrelated services before a speaker replies.
    other_devices.retain(|candidate| !receivers.contains(candidate));
    receivers
        .into_iter()
        .chain(other_devices)
        .take(MAX_LOCATIONS)
        .collect()
}

fn resolve_devices(mdns: Vec<Device>, locations: &[(Url, IpAddr)]) -> Vec<Device> {
    let mut devices: BTreeMap<_, _> = BTreeMap::new();
    for batch in locations.chunks(8) {
        let found = std::thread::scope(|s| {
            batch
                .iter()
                .map(|(url, sender)| s.spawn(|| probe_location(url, *sender, &mdns)))
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(|j| j.join().ok()?.ok())
                .flatten()
                .collect::<Vec<_>>()
        });
        for device in found {
            devices.insert(device.id.clone(), device);
        }
    }
    for device in mdns {
        devices.insert(device.id.clone(), device);
    }
    let mut devices: Vec<_> = devices.into_values().collect();
    devices.sort_by_key(|d| d.name.to_lowercase());
    devices
}

/// Discovers renderers on the calling host's LAN without starting playback.
/// # Errors
/// Returns an error if neither discovery transport could open its sockets.
pub fn discover() -> Result<Vec<Device>> {
    std::thread::scope(|s| {
        let cast = s.spawn(chromecasts);
        let locations = ssdp();
        let cast = cast.join().map_err(|_| "Cast discovery failed.")?;
        if let (Err(a), Err(b)) = (&locations, &cast) {
            return Err(format!("Discovery failed: {a}; {b}"));
        }
        Ok(resolve_devices(
            cast.unwrap_or_default(),
            &locations.unwrap_or_default(),
        ))
    })
}

#[cfg(all(test, feature = "testing"))]
#[path = "discovery_tests.rs"]
mod network_tests;

#[cfg(test)]
mod tests {
    use super::*;
    const STREAMER: &str = "<root xmlns='urn:schemas-upnp-org:device-1-0'><device>
        <deviceType>urn:dial-multiscreen-org:device:dial:1</deviceType>
        <friendlyName>Living room</friendlyName><modelName>Google TV Streamer</modelName>
        <UDN>uuid:9C54D0ED-4183-4BA2-ACB3-569FF85D0171</UDN></device></root>";

    #[test]
    fn dial_receiver_requires_cast_status_and_uses_the_same_uuid_as_mdns() {
        let doc = Document::parse(STREAMER).unwrap();
        let (addr, responder) = chromecast::tests::answer_status("RECEIVER_STATUS");
        let receiver = probe_dial(&doc, addr, &[]).unwrap();
        responder.join().unwrap();
        assert_eq!(receiver.name, "Living room");
        assert_eq!(receiver.protocol, Protocol::Chromecast);
        assert_eq!(receiver.address, addr.to_string());
        assert_eq!(receiver.id, "cast:9c54d0ed41834ba2acb3569ff85d0171");

        let (addr, responder) = chromecast::tests::answer_status("INVALID_REQUEST");
        assert!(probe_dial(&doc, addr, &[]).is_none());
        responder.join().unwrap();
    }

    #[test]
    fn known_mdns_id_or_endpoint_skips_the_dial_connection() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let doc = Document::parse(STREAMER).unwrap();
        for (port, id) in [
            (addr.port() - 1, "9c54d0ed41834ba2acb3569ff85d0171"),
            (addr.port(), "different"),
        ] {
            let info = mdns_sd::ServiceInfo::new(
                CAST,
                "Living room",
                "unit.local.",
                "127.0.0.1",
                port,
                &[("id", id)][..],
            )
            .unwrap();
            let known = cast_device(&info.as_resolved_service()).unwrap();
            assert!(probe_dial(&doc, addr, &[known]).is_none());
        }
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn embedded_dial_service_without_a_uuid_uses_its_own_name_and_the_senders_address() {
        let doc = Document::parse(
            "<root><device><friendlyName>Root device</friendlyName><deviceList><device>
             <deviceType>urn:vendor:device:TV:1</deviceType><friendlyName> </friendlyName>
             <modelName>Bedroom TV</modelName><serviceList><service>
             <serviceType>urn:dial-multiscreen-org:service:dial:1</serviceType>
             </service></serviceList></device></deviceList></device></root>",
        )
        .unwrap();
        let (addr, responder) = chromecast::tests::answer_status("RECEIVER_STATUS");
        let receiver = probe_dial(&doc, addr, &[]).unwrap();
        responder.join().unwrap();
        assert_eq!(receiver.name, "Bedroom TV");
        assert_eq!(receiver.id, format!("cast@{addr}"));
        assert_eq!(receiver.address, addr.to_string());
    }

    #[test]
    fn resolved_cast_uses_advertised_port_name_and_stable_id() {
        let info = mdns_sd::ServiceInfo::new(
            CAST,
            "Living room",
            "unit.local.",
            "127.0.0.1",
            8010,
            &[("id", "unit-1"), ("fn", "Kitchen"), ("ca", "2052")][..],
        )
        .unwrap();
        let receiver = cast_device(&info.as_resolved_service()).unwrap();
        assert_eq!(receiver.name, "Kitchen");
        assert!(receiver.audio_only);
        assert_eq!(receiver.id, "cast:unit-1");
        assert_eq!(receiver.address, "127.0.0.1:8010");
    }
    #[cfg(feature = "testing")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn search_datagram_resolves_one_renderer_from_duplicate_replies() {
        let renderer = crate::testing::Renderer::start().await;
        let endpoint = renderer.device.address.clone();
        let speaker = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = speaker.local_addr().unwrap().port();
        let task = std::thread::spawn(move || {
            let mut buf = [0; 512];
            speaker
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let (len, to) = speaker.recv_from(&mut buf).unwrap();
            assert!(
                std::str::from_utf8(&buf[..len])
                    .unwrap()
                    .contains("MediaRenderer:1")
            );
            let reply = format!("HTTP/1.1 200 OK\r\nLOCATION: {endpoint}\r\n\r\n");
            for _ in 0..2 {
                speaker.send_to(reply.as_bytes(), to).unwrap();
            }
        });
        let result = tokio::task::spawn_blocking(move || {
            let socket = search_socket(
                Ipv4Addr::LOCALHOST,
                SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
            )
            .unwrap();
            let locations = read_ssdp(
                &[socket],
                SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
                Duration::from_millis(300),
            );
            resolve_devices(Vec::new(), &locations)
        })
        .await
        .unwrap();
        task.join().unwrap();
        assert_eq!(result, vec![renderer.device]);
    }
}

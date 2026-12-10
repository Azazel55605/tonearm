use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent};
use url::Url;

use super::{Device, Protocol, Result, http_url, socket_address};

const CAST: &str = "_googlecast._tcp.local.";
const WINDOW: Duration = Duration::from_secs(3);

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
            .map_or_else(|| format!("cast@{addr}"), |id| format!("cast:{id}")),
        name: info
            .get_property_val_str("fn")
            .unwrap_or(info.get_hostname())
            .to_owned(),
        protocol: Protocol::Chromecast,
        address: addr.to_string(),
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
const RECEIVER_TYPES: [&str; 3] = [
    "urn:schemas-upnp-org:device:MediaRenderer",
    "urn:schemas-upnp-org:device:ZonePlayer",
    "urn:schemas-upnp-org:service:AVTransport",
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

fn probe_location(url: &Url, sender: IpAddr) -> Option<Device> {
    // A reply may only advertise a description on its own host. Resolve names
    // once per candidate, off the UDP receive loop.
    let addr = socket_address(url.host_str()?, url.port_or_known_default()?).ok()?;
    if addr.ip() != sender {
        return None;
    }
    Device::probe(Protocol::Upnp, url.as_str()).ok()
}

fn ssdp() -> Result<Vec<Device>> {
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

fn read_ssdp(sockets: &[UdpSocket], to: SocketAddrV4, window: Duration) -> Vec<Device> {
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
    let urls: Vec<_> = receivers
        .into_iter()
        .chain(other_devices)
        .take(MAX_LOCATIONS)
        .collect();
    let mut result = Vec::new();
    for batch in urls.chunks(8) {
        result.extend(std::thread::scope(|s| {
            batch
                .iter()
                .map(|(url, sender)| s.spawn(|| probe_location(url, *sender)))
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(|j| j.join().ok().flatten())
                .collect::<Vec<_>>()
        }));
    }
    result
}

/// Discovers renderers on the calling host's LAN without starting playback.
/// # Errors
/// Returns an error if neither discovery transport could open its sockets.
pub fn discover() -> Result<Vec<Device>> {
    std::thread::scope(|s| {
        let cast = s.spawn(chromecasts);
        let upnp = ssdp();
        let cast = cast.join().map_err(|_| "Cast discovery failed.")?;
        if let (Err(a), Err(b)) = (&upnp, &cast) {
            return Err(format!("Discovery failed: {a}; {b}"));
        }
        let devices: BTreeMap<_, _> = upnp
            .into_iter()
            .flatten()
            .chain(cast.into_iter().flatten())
            .map(|d| (d.id.clone(), d))
            .collect();
        let mut devices: Vec<_> = devices.into_values().collect();
        devices.sort_by_key(|d| d.name.to_lowercase());
        Ok(devices)
    })
}

#[cfg(all(test, feature = "testing"))]
#[path = "discovery_tests.rs"]
mod network_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolved_cast_uses_advertised_port_name_and_stable_id() {
        let info = mdns_sd::ServiceInfo::new(
            CAST,
            "Living room",
            "unit.local.",
            "127.0.0.1",
            8010,
            &[("id", "unit-1"), ("fn", "Kitchen")][..],
        )
        .unwrap();
        let receiver = cast_device(&info.as_resolved_service()).unwrap();
        assert_eq!(receiver.name, "Kitchen");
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
            read_ssdp(
                &[socket],
                SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
                Duration::from_millis(300),
            )
        })
        .await
        .unwrap();
        task.join().unwrap();
        assert_eq!(result, vec![renderer.device]);
    }
}

use std::collections::{BTreeMap, HashSet};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent};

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

const SEARCH: &str = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";

fn search_socket(ip: std::net::Ipv4Addr, to: std::net::SocketAddrV4) -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind((ip, 0))?;
    socket2::SockRef::from(&socket).set_multicast_if_v4(&ip)?;
    socket.set_nonblocking(true)?;
    socket.send_to(SEARCH.as_bytes(), to)?;
    Ok(socket)
}

fn location(reply: &[u8], peer: SocketAddr) -> Option<String> {
    let reply = std::str::from_utf8(reply).ok()?;
    let (_, address) = reply
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("location"))?;
    let url = http_url(address).ok()?;
    let addr = socket_address(url.host_str()?, url.port_or_known_default()?).ok()?;
    (addr.ip() == peer.ip()).then(|| url.to_string())
}

fn ssdp() -> Result<Vec<Device>> {
    let multicast = std::net::SocketAddrV4::new(std::net::Ipv4Addr::new(239, 255, 255, 250), 1900);
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    let mut sockets: Vec<_> = interfaces
        .into_iter()
        .filter(|i| i.is_oper_up() && !i.is_loopback())
        .filter_map(|i| match i.ip() {
            std::net::IpAddr::V4(ip) => search_socket(ip, multicast).ok(),
            std::net::IpAddr::V6(_) => None,
        })
        .collect();
    if sockets.is_empty() {
        sockets.push(
            search_socket(std::net::Ipv4Addr::UNSPECIFIED, multicast).map_err(|e| e.to_string())?,
        );
    }
    Ok(read_ssdp(&sockets, WINDOW))
}

fn read_ssdp(sockets: &[UdpSocket], window: Duration) -> Vec<Device> {
    let until = Instant::now() + window;
    let mut urls = HashSet::new();
    let mut buf = [0; 8192];
    while Instant::now() < until && urls.len() < 32 {
        for socket in sockets {
            for _ in 0..32 {
                let Ok((size, peer)) = socket.recv_from(&mut buf) else {
                    break;
                };
                if let Some(url) = location(&buf[..size], peer) {
                    urls.insert(url);
                }
                if urls.len() >= 32 {
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let urls: Vec<_> = urls.into_iter().collect();
    let mut result = Vec::new();
    for batch in urls.chunks(8) {
        result.extend(std::thread::scope(|s| {
            batch
                .iter()
                .map(|u| s.spawn(|| Device::probe(Protocol::Upnp, u)))
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(|j| j.join().ok()?.ok())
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

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "testing")]
    use std::net::{Ipv4Addr, SocketAddrV4};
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
            read_ssdp(&[socket], Duration::from_millis(300))
        })
        .await
        .unwrap();
        task.join().unwrap();
        assert_eq!(result, vec![renderer.device]);
    }
}

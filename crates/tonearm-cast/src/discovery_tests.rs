use super::*;
use axum::{Router, routing::get};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const SONOS_PATH: &str = "/xml/device_description.xml";
const CONSOLE_PATH: &str = "/upnp/console/descriptor-47.xml";

#[test]
fn finds_the_description_of_a_receiver_that_only_answers_dial_searches() {
    let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    receiver
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let to = SocketAddrV4::new(Ipv4Addr::LOCALHOST, receiver.local_addr().unwrap().port());
    let url = "http://127.0.0.1:8008/ssdp/device-desc.xml";
    let responder = std::thread::spawn(move || {
        let mut buf = [0; 512];
        loop {
            let (len, peer) = receiver.recv_from(&mut buf).unwrap();
            if std::str::from_utf8(&buf[..len])
                .unwrap()
                .lines()
                .any(|l| l == "ST: urn:dial-multiscreen-org:service:dial:1")
            {
                let reply =
                    format!("HTTP/1.1 200 OK\r\nST: {DIAL_SERVICE}:1\r\nLOCATION: {url}\r\n\r\n");
                assert!(location(reply.as_bytes()).unwrap().1);
                receiver.send_to(reply.as_bytes(), peer).unwrap();
                break;
            }
        }
    });
    let socket = search_socket(Ipv4Addr::LOCALHOST, to).unwrap();
    let locations = read_ssdp(&[socket], to, Duration::from_millis(300));
    responder.join().unwrap();
    assert_eq!(
        locations,
        [(Url::parse(url).unwrap(), IpAddr::V4(Ipv4Addr::LOCALHOST))]
    );
}

fn renderer(name: &str, udn: &str) -> String {
    format!(
        "<device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
        <friendlyName>{name}</friendlyName><UDN>uuid:{udn}</UDN><serviceList><service>
        <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
        <controlURL>/MediaRenderer/AVTransport/Control</controlURL>
        </service></serviceList></device>"
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn discovers_zoneplayers_and_root_only_consoles_using_their_advertised_locations() {
    let reads = Arc::new(AtomicUsize::new(0));
    let media_server = "<device><deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType>
        <UDN>uuid:library</UDN><serviceList><service>
        <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
        <controlURL>/MediaServer/AVTransport/Control</controlURL></service></serviceList></device>";
    let sonos = format!(
        "<root><device><deviceType>urn:schemas-upnp-org:device:ZonePlayer:1</deviceType>
        <UDN>uuid:RINCON_TEST</UDN><deviceList>{media_server}{}</deviceList></device></root>",
        renderer("Kitchen SYMFONISK", "RINCON_TEST_MR")
    );
    let console = format!("<root>{}</root>", renderer("Xbox", "test-console"));
    let count = reads.clone();
    let app = Router::new()
        .route(
            SONOS_PATH,
            get(move || {
                count.fetch_add(1, Ordering::SeqCst);
                std::future::ready(sonos.clone())
            }),
        )
        .route(
            CONSOLE_PATH,
            get(move || std::future::ready(console.clone())),
        )
        .route(
            "/library.xml",
            get(move || std::future::ready(format!("<root>{media_server}</root>"))),
        );
    let http = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let base = format!("http://{}", http.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(http, app).await.unwrap() });

    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    udp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let to = SocketAddrV4::new(Ipv4Addr::LOCALHOST, udp.local_addr().unwrap().port());
    let locations = base.clone();
    let responder = std::thread::spawn(move || {
        let mut zone_queries = 0;
        let mut buf = [0; 512];
        loop {
            let (n, peer) = udp.recv_from(&mut buf).unwrap();
            let query = std::str::from_utf8(&buf[..n]).unwrap();
            let target = query.lines().find_map(|l| l.strip_prefix("ST: ")).unwrap();
            let reply = |target, path| {
                let packet = format!(
                    "HTTP/1.1 200 OK\r\nST: {target}\r\nLoCaTiOn: {locations}{path}\r\n\r\n"
                );
                udp.send_to(packet.as_bytes(), peer).unwrap();
            };
            match target {
                "urn:schemas-upnp-org:device:ZonePlayer:1" => {
                    zone_queries += 1;
                    if zone_queries == 2 {
                        reply(target, SONOS_PATH);
                    }
                }
                "upnp:rootdevice" => reply(target, "/library.xml"),
                "ssdp:all" => {
                    // This receiver only answers the broader search, with a vendor-specific path.
                    reply("upnp:rootdevice", CONSOLE_PATH);
                    reply("upnp:rootdevice", SONOS_PATH);
                    assert_eq!(zone_queries, 2);
                    break;
                }
                _ => {}
            }
        }
    });

    let mut found = tokio::task::spawn_blocking(move || {
        let socket = search_socket(Ipv4Addr::LOCALHOST, to).unwrap();
        let locations = read_ssdp(&[socket], to, Duration::from_secs(2));
        resolve_devices(Vec::new(), &locations)
    })
    .await
    .unwrap();
    responder.join().unwrap();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].id, "upnp:uuid:RINCON_TEST_MR");
    assert_eq!(found[0].address, format!("{base}{SONOS_PATH}"));
    assert_eq!(found[1].name, "Xbox");
    assert_eq!(found[1].address, format!("{base}{CONSOLE_PATH}"));
    let sonos_url = Url::parse(&found[0].address).unwrap();
    assert!(probe_location(&sonos_url, Ipv4Addr::new(127, 0, 0, 2).into(), &[]).is_err());
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

//! The documented LAN commands. Replies always arrive on UDP 4002.
//! Never address a device from a field in a discovery reply.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use utoipa::ToSchema;

pub(crate) const CONTROL: u16 = 4003;
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const DISCOVER: u16 = 4001;

#[derive(Debug, Clone, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    #[schema(value_type = String)]
    pub address: Ipv4Addr,
    pub model: String,
}

pub(crate) fn private(address: Ipv4Addr) -> bool {
    address.is_private() && !matches!(address.octets()[3], 0 | 255)
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    pub on_off: u8,
    pub brightness: u8,
    pub color: Rgb,
    #[serde(default)]
    pub color_tem_in_kelvin: u16,
}

#[derive(Deserialize)]
struct Packet {
    msg: Message,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", content = "data")]
enum Message {
    #[serde(rename = "scan")]
    Scan { sku: String, ip: Ipv4Addr },
    #[serde(rename = "devStatus")]
    Status(Snapshot),
}

pub(crate) enum Reply {
    Found(Found),
    Status(Snapshot),
}

pub(crate) fn parse(address: Ipv4Addr, bytes: &[u8]) -> Option<Reply> {
    match serde_json::from_slice::<Packet>(bytes).ok()?.msg {
        Message::Scan { sku, ip }
            if address == ip
                && !sku.is_empty()
                && sku.len() <= 48
                && !sku.chars().any(char::is_control) =>
        {
            Some(Reply::Found(Found {
                address,
                model: sku,
            }))
        }
        Message::Status(s)
            if s.on_off <= 1
                && s.brightness <= 100
                && (s.brightness > 0 || s.on_off == 0)
                && (s.color_tem_in_kelvin == 0
                    || (2000..=9000).contains(&s.color_tem_in_kelvin)) =>
        {
            Some(Reply::Status(s))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Power(u8),
    Brightness(u8),
    Color(Rgb, u16),
    Status,
}

impl Command {
    fn json(self) -> Value {
        let (cmd, data) = match self {
            Self::Power(n) => ("turn", json!({"value":n})),
            Self::Brightness(n) => ("brightness", json!({"value":n})),
            Self::Color(color, kelvin) => {
                ("colorwc", json!({"color":color,"colorTemInKelvin":kelvin}))
            }
            Self::Status => ("devStatus", json!({})),
        };
        json!({"msg":{"cmd":cmd,"data":data}})
    }
}

pub(crate) struct Lan {
    socket: UdpSocket,
    port: u16,
}

impl Lan {
    pub fn bind() -> std::io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 4002))?;
        socket.set_nonblocking(true)?;
        socket.set_multicast_ttl_v4(1)?;
        Ok(Self {
            socket,
            port: CONTROL,
        })
    }

    pub fn scan(&self) -> bool {
        let packet = br#"{"msg":{"cmd":"scan","data":{"account_topic":"reserve"}}}"#;
        let sock = socket2::SockRef::from(&self.socket);
        let mut sent = false;
        // A Docker host can have several bridges in addition to its LAN.
        for iface in if_addrs::get_if_addrs().unwrap_or_default() {
            if let std::net::IpAddr::V4(ip) = iface.ip()
                && !ip.is_loopback()
                && !ip.is_unspecified()
                && sock.set_multicast_if_v4(&ip).is_ok()
            {
                let _ = self.socket.join_multicast_v4(&GROUP, &ip);
                sent |= self.socket.send_to(packet, (GROUP, DISCOVER)).is_ok();
            }
        }
        sent || self.socket.send_to(packet, (GROUP, DISCOVER)).is_ok()
    }

    pub fn replies(&self, mut handle: impl FnMut(Ipv4Addr, Reply)) {
        let mut buf = [0; 2048];
        // Cap work per tick even on a noisy network.
        for _ in 0..64 {
            let Ok((len, SocketAddr::V4(peer))) = self.socket.recv_from(&mut buf) else {
                break;
            };
            let ip = *peer.ip();
            if (private(ip) || (cfg!(test) && ip.is_loopback()))
                && let Some(reply) = parse(ip, &buf[..len])
            {
                handle(ip, reply);
            }
        }
    }

    pub fn send(&self, ip: Ipv4Addr, command: Command) -> bool {
        self.socket
            .send_to(command.json().to_string().as_bytes(), (ip, self.port))
            .is_ok()
    }

    #[cfg(test)]
    pub fn simulated(port: u16) -> Self {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        Self { socket, port }
    }
}

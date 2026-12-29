use super::{Service, Socket, session};
use crate::AppState;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::Weak,
    time::Duration,
};
use syncspin_core::endpoint::is_path_absolute;
use tokio::time::{sleep, timeout};

pub(crate) fn discover(daemon: &ServiceDaemon, state: &AppState, port: u16) {
    let name = &state.settings.config.mdns.name;
    let host = format!(
        "tonearm-{}.local.",
        super::digest(&state.sendspin.identity.public_base64())[..12]
            .to_ascii_lowercase()
            .replace('_', "a")
    );
    let txt = [("path", "/sendspin"), ("name", name.as_str())];
    if let Ok(info) = ServiceInfo::new(
        "_sendspin-server._tcp.local.",
        name,
        &host,
        "",
        port,
        &txt[..],
    ) {
        let _ = daemon.register(info.enable_addr_auto());
    }
    let Ok(rx) = daemon.browse("_sendspin._tcp.local.") else {
        return;
    };
    let weak = std::sync::Arc::downgrade(&state.sendspin);
    tokio::spawn(async move {
        let mut players = HashMap::<String, (String, tokio::sync::oneshot::Sender<()>)>::new();
        while let Ok(event) = rx.recv_async().await {
            match event {
                ServiceEvent::ServiceResolved(info) => {
                    let name = info.get_fullname().to_owned();
                    let Some(url) = endpoint(&info) else { continue };
                    if players.get(&name).is_some_and(|(old, _)| *old == url) || players.len() >= 64
                    {
                        continue;
                    }
                    let (stop, rx) = tokio::sync::oneshot::channel();
                    players.insert(name, (url.clone(), stop));
                    tokio::spawn(dial(weak.clone(), url, rx));
                }
                ServiceEvent::ServiceRemoved(_, name) => {
                    players.remove(&name);
                }
                _ => (),
            }
        }
    });
}
fn endpoint(info: &mdns_sd::ResolvedService) -> Option<String> {
    let port = info.get_port();
    let path = info.get_property_val_str("path").unwrap_or("/sendspin");
    if port < 1024 || !is_path_absolute(path) {
        return None;
    }
    let addr = info
        .get_addresses()
        .iter()
        .map(mdns_sd::ScopedIp::to_ip_addr)
        .filter(|ip| match ip {
            IpAddr::V4(ip) => ip.is_private(),
            IpAddr::V6(ip) => ip.is_unique_local(),
        })
        .min_by_key(|ip| !ip.is_ipv4())?;
    Some(format!("ws://{}{path}", SocketAddr::new(addr, port)))
}
async fn dial(weak: Weak<Service>, url: String, mut stop: tokio::sync::oneshot::Receiver<()>) {
    loop {
        let Some(ss) = weak.upgrade() else { break };
        let Ok(_permit) = ss.connections.clone().acquire_owned().await else {
            break;
        };
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(65535))
            .max_frame_size(Some(65535));
        let connection = tokio_tungstenite::connect_async_with_config(&url, Some(config), true);
        if let Ok(Ok((ws, _))) = timeout(Duration::from_secs(5), connection).await {
            // A withdrawn advertisement prevents redial, without interrupting
            // an established player that stopped advertising when it joined.
            let _ = session(ss, Socket::Outgoing(Box::new(ws)), false).await;
        }
        tokio::select! {_=&mut stop=>break,()=sleep(Duration::from_secs(8))=>()}
    }
}

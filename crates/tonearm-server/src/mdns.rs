//! Announces the server on the local network as `_tonearm._tcp` so apps can
//! find it without typing an address. Inside Docker this only reaches the
//! LAN with host networking; otherwise apps connect by address.

use mdns_sd::{ServiceDaemon, ServiceInfo};

pub const SERVICE_TYPE: &str = "_tonearm._tcp.local.";

/// Starts announcing. Keep the returned daemon alive; dropping it stops.
#[must_use]
pub fn announce(name: &str, port: u16) -> Option<ServiceDaemon> {
    let daemon = match ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!(error = %e, "mDNS unavailable; apps must connect by address");
            return None;
        }
    };
    let host = hostname();
    let properties = [("version", env!("CARGO_PKG_VERSION")), ("api", "/api/v1")];
    let info = match ServiceInfo::new(
        SERVICE_TYPE,
        name,
        &format!("{host}.local."),
        "",
        port,
        &properties[..],
    ) {
        Ok(i) => i.enable_addr_auto(),
        Err(e) => {
            tracing::warn!(error = %e, "could not describe mDNS service");
            return None;
        }
    };
    match daemon.register(info) {
        Ok(()) => {
            tracing::info!(%name, port, "announced on the local network (mDNS)");
            Some(daemon)
        }
        Err(e) => {
            tracing::warn!(error = %e, "mDNS announcement failed");
            None
        }
    }
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|h| h.trim().to_owned())
        .filter(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or_else(|| "tonearm".into())
}

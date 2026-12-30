//! Power and network gates only affect the automatic part of the queue.
use super::{Network, Policy};

#[derive(Clone, Copy, Default)]
pub(super) struct Conditions {
    pub wifi: bool,
    pub unmetered: bool,
    pub powered: bool,
}

impl Conditions {
    pub(super) fn blocked(self, policy: &Policy) -> Option<&'static str> {
        match policy.network {
            Network::Wifi if !self.wifi => Some("wifi"),
            Network::Unmetered if !self.unmetered => Some("unmetered"),
            _ if policy.charging_only && !self.powered => Some("charging"),
            _ => None,
        }
    }
}

#[cfg(target_os = "android")]
pub(super) fn current() -> Conditions {
    let bits = crate::android::download_conditions();
    Conditions {
        wifi: bits & 1 != 0,
        unmetered: bits & 2 != 0,
        powered: bits & 4 != 0,
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn current() -> Conditions {
    use std::{
        sync::{Mutex, PoisonError},
        time::{Duration, Instant},
    };
    // Desktop OS calls are much more expensive than checking the Android flags.
    static CACHE: Mutex<Option<(Instant, Conditions)>> = Mutex::new(None);
    let mut cached = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, value)) = *cached
        && at.elapsed() < Duration::from_secs(2)
    {
        return value;
    }
    let value = read();
    *cached = Some((Instant::now(), value));
    value
}

#[cfg(windows)]
fn read() -> Conditions {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    use windows::System::Power::{PowerManager, PowerSupplyStatus};
    let connection = NetworkInformation::GetInternetConnectionProfile().ok();
    Conditions {
        wifi: connection
            .as_ref()
            .is_some_and(|p| p.IsWlanConnectionProfile().unwrap_or(false)),
        unmetered: connection
            .and_then(|p| p.GetConnectionCost().ok())
            .is_some_and(|c| {
                c.NetworkCostType().ok() == Some(NetworkCostType::Unrestricted)
                    && c.Roaming().ok() == Some(false)
            }),
        powered: PowerManager::PowerSupplyStatus().ok() == Some(PowerSupplyStatus::Adequate),
    }
}

#[cfg(target_os = "linux")]
fn read() -> Conditions {
    use gtk::{
        gio,
        glib::{Variant, variant::ToVariant},
    };
    use std::{collections::HashMap, fs};
    // NetworkManager reports the primary connection and its metering policy.
    // Unknown cost must never be treated as confirmation of an unmetered link.
    let network = || {
        let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()?;
        let name = "org.freedesktop.NetworkManager";
        let result = bus
            .call_sync(
                Some(name),
                "/org/freedesktop/NetworkManager",
                "org.freedesktop.DBus.Properties",
                "GetAll",
                Some(&(name,).to_variant()),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                300,
                gio::Cancellable::NONE,
            )
            .ok()?;
        let (properties,) = result.get::<(HashMap<String, Variant>,)>()?;
        let kind = properties.get("PrimaryConnectionType")?.str()?;
        let cost = properties.get("Metered").and_then(Variant::get::<u32>);
        Some((
            kind == "802-11-wireless",
            !kind.is_empty() && matches!(cost, Some(2 | 4)),
        ))
    };
    let (wifi, unmetered) = network().unwrap_or_default();
    let mut powered = false;
    let mut battery = false;
    if let Ok(devices) = fs::read_dir("/sys/class/power_supply") {
        for device in devices.flatten() {
            let field = |key| fs::read_to_string(device.path().join(key)).unwrap_or_default();
            if field("scope").trim() == "Device" {
                continue;
            }
            if field("type").trim() == "Battery" {
                battery |= field("present").trim() != "0";
                powered |= field("status").trim() == "Charging";
            } else {
                powered |= field("online").trim() == "1";
            }
        }
        powered |= !battery;
    }
    Conditions {
        wifi,
        unmetered,
        powered,
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
fn read() -> Conditions {
    Conditions::default()
}

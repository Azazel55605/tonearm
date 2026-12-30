use super::{AppState, Scene, Target, store::Endpoint};
use crate::{
    casting_system::{self, Focus, Remote},
    playback,
};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tonearm_cast::{Snapshot, connect::Choice};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Port {
    pub id: String,
    pub name: String,
    pub key: Option<String>,
    pub trigger: bool,
    pub direct: bool,
}

fn port(device: playback::OutputDevice) -> Port {
    let playback::OutputDevice { id, name, direct } = device;
    #[cfg(target_os = "android")]
    let key = if id == crate::android::SYSTEM {
        Some(id.clone())
    } else {
        crate::reconnect::identity(&crate::android::sound_keys(&id)).map(str::to_owned)
    };
    #[cfg(not(target_os = "android"))]
    let key = Some(id.clone());
    let trigger = key.is_some()
        && (id.starts_with("pw:node:")
            || id.starts_with("hw:")
            || id.starts_with("wasapi:")
            || cfg!(target_os = "android") && id != "android");
    Port {
        id,
        name,
        key,
        trigger,
        direct,
    }
}

pub fn ports(s: &AppState) -> Vec<Port> {
    #[cfg(any(target_os = "linux", windows))]
    let devices = s
        .desktop
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .list
        .clone();
    #[cfg(not(any(target_os = "linux", windows)))]
    let devices = {
        let _ = s;
        playback::devices()
    };
    devices
        .into_iter()
        .filter(|d| d.id != playback::SILENT)
        .map(port)
        .collect()
}

pub fn resolve<'a>(list: &'a [Port], key: &str) -> Result<&'a Port, String> {
    let mut found = list.iter().filter(|p| p.key.as_deref() == Some(key));
    let first = found.next().ok_or(
        "The mapped output is missing or needs permission. Check the connection and map it again.",
    )?;
    if found.next().is_some() {
        return Err(
            "More than one output matches. Choose a unique device before running this scene."
                .into(),
        );
    }
    Ok(first)
}

pub fn selected(s: &AppState) -> String {
    s.playback().output().to_owned()
}

pub fn switch(app: &AppHandle, s: &AppState, from: &str, to: &Port) -> Result<(), String> {
    let key = to
        .key
        .as_deref()
        .ok_or("Choose a uniquely identified output.")?;
    if resolve(&ports(s), key)?.id != to.id {
        return Err("The port changed. Check the output again.".into());
    }
    #[cfg(any(target_os = "linux", windows))]
    let desk = s
        .desktop
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut p = s.playback();
    if p.output() != from || s.cast_system.active() {
        return Err("The output changed. Review the scene again.".into());
    }
    #[cfg(target_os = "android")]
    {
        if to.id.starts_with("usb-host:") && !crate::android::usb_ready(&to.id) {
            return Err("Select the USB device in Output and grant access first.".into());
        }
        crate::android::select_output(&to.id, false)?;
        p.cancel_resume();
    }
    #[cfg(any(target_os = "linux", windows))]
    crate::desktop_audio::switch(app, &mut p, &desk, &to.id);
    #[cfg(not(any(target_os = "linux", windows)))]
    crate::switch_output(app, &mut p, &to.id);
    Ok(())
}

pub struct Plan {
    pub room: Option<String>,
    pub output: Option<Port>,
    pub focus: Option<Focus>,
    pub remote: Option<(Remote, Snapshot)>,
    pub name: String,
    pub warnings: Vec<String>,
}

fn receiver(s: &AppState, id: i64, uid: Option<&str>) -> Result<Focus, String> {
    let devices = s.server.get("cast/devices")?;
    let item = devices
        .as_array()
        .and_then(|list| list.iter().find(|row| row["id"] == id))
        .ok_or("This receiver was removed. Choose a receiver again.")?;
    let device: tonearm_cast::Device =
        serde_json::from_value(item["device"].clone()).map_err(|e| e.to_string())?;
    if uid.is_some_and(|expected| device.id != expected) {
        return Err("The receiver changed. Map this scene again.".into());
    }
    if item["status"] == "offline" {
        return Err("This receiver is offline.".into());
    }
    if item["status"] == "busy" {
        return Err("Another application is using the receiver.".into());
    }
    Ok(Focus::Shared { id, device })
}

fn player(s: &AppState, id: &str, room: bool) -> Result<Option<Focus>, String> {
    let directory = s.server.get("connect")?;
    let entry = directory["players"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["id"] == id))
        .ok_or("This player is offline or no longer shared.")?;
    if entry["here"] == true {
        if room {
            return Ok(None);
        }
        return Err("Choose local playback for this player.".into());
    }
    Ok(Some(Focus::Connect {
        id: id.into(),
        device: Choice {
            id: id.into(),
            name: entry["name"].as_str().unwrap_or("Player").into(),
        },
    }))
}

fn remote_target(s: &AppState, e: &Endpoint) -> Result<Option<Focus>, String> {
    match e {
        Endpoint::Player { id } => player(s, id, false),
        Endpoint::Receiver { id, uid } => receiver(s, *id, Some(uid)).map(Some),
        Endpoint::Room { id } => {
            let rooms = s.server.get("rooms")?;
            let room = rooms["rooms"]
                .as_array()
                .and_then(|a| a.iter().find(|p| p["id"] == *id))
                .ok_or("This room ended. Choose an active room.")?;
            let target = &room["leader"]["target"];
            if let Some(device) = target["device"].as_i64() {
                receiver(s, device, None).map(Some)
            } else {
                player(
                    s,
                    target["player"].as_str().ok_or("The room has no leader.")?,
                    true,
                )
            }
        }
        Endpoint::Output { .. } => Err("Choose a receiver, room or player.".into()),
    }
}

fn local_route(s: &AppState, scene: &Scene, mapping: Option<&Endpoint>) -> Result<Plan, String> {
    let current = s.cast_system.focus();
    let mut out = None;
    let mut warnings = Vec::new();
    let focus = match scene.target {
        Target::Current => current.clone(),
        Target::Local => None,
        kind => {
            let endpoint = mapping
                .filter(|e| e.target() == kind)
                .ok_or("Map this scene to a destination on this device first.")?;
            if let Endpoint::Output { key } = endpoint {
                let target = resolve(&ports(s), key)?.clone();
                #[cfg(target_os = "android")]
                if target.id.starts_with("usb-host:") && !crate::android::usb_ready(&target.id) {
                    return Err("Select the USB output and grant access first.".into());
                }
                out = Some(target);
                None
            } else {
                remote_target(s, endpoint)?
            }
        }
    };
    if current != focus && matches!(current, Some(Focus::Direct { .. })) {
        return Err("Leave the direct receiver before switching outputs.".into());
    }
    if current != focus && current.is_some() {
        warnings
            .push("Switching controls leaves playback on the previous receiver unchanged.".into());
    }
    let name = match &focus {
        Some(Focus::Connect { device, .. }) => device.name.clone(),
        Some(Focus::Shared { device, .. } | Focus::Direct { device }) => device.name.clone(),
        None => out.as_ref().map_or_else(|| selected(s), |p| p.name.clone()),
    };
    let room = match mapping {
        Some(Endpoint::Room { id }) if scene.target == Target::Room => Some(id.clone()),
        _ => None,
    };
    Ok(Plan {
        room,
        output: out,
        focus,
        remote: None,
        name,
        warnings,
    })
}

pub async fn plan(
    app: &AppHandle,
    scene: &Scene,
    endpoint: Option<Endpoint>,
) -> Result<Plan, String> {
    let s = app.state::<AppState>();
    let sc = scene.clone();
    let mut p =
        crate::blocking(app.clone(), move |s| local_route(s, &sc, endpoint.as_ref())).await?;
    if let Some(focus) = &p.focus {
        let (remote, _) = casting_system::remote_for(&s, focus).await?;
        let snap = remote.request(None).await?;
        p.remote = Some((remote, snap));
    }
    Ok(p)
}

/// Use the host controls so a pause also holds guest requests. Only transport
/// is forwarded. No settings from the scene are sent to the room.
pub async fn room_transport(
    s: &AppState,
    id: &str,
    snap: &Snapshot,
    play: bool,
) -> Result<(), String> {
    let s = s.clone();
    let path = format!("rooms/{id}");
    let body = serde_json::json!({"type":"sceneTransport","play":play,"sessionId":snap.session_id,"revision":snap.revision});
    tokio::task::spawn_blocking(move || s.server.send("POST", &path, Some(&body)))
        .await
        .map_err(|e| e.to_string())??;
    Ok(())
}

pub fn same_queue(before: &Snapshot, after: &Snapshot) -> bool {
    before.session_id == after.session_id
        && before.revision == after.revision
        && before.load_id == after.load_id
        && before.index == after.index
}

pub async fn ambient_id(app: &AppHandle, scene: &Scene) -> Result<i64, String> {
    let Some(tonearm_core::scenes::Ambient::Source { mix }) = &scene.ambient else {
        return Err("Choose an ambient sound.".into());
    };
    let data = serde_json::json!({"name":scene.name,"mix":mix});
    crate::blocking(app.clone(), move |s| {
        let item = s
            .server
            .send("POST", "providers/ambient/mix", Some(&data))?;
        item["track"]["id"]
            .as_i64()
            .ok_or_else(|| "The server could not create the ambient track.".into())
    })
    .await
}

pub async fn ambient_available(app: &AppHandle) -> Result<bool, String> {
    crate::blocking(app.clone(), |s| {
        let providers = s.server.get("providers")?;
        Ok(providers.as_array().is_some_and(|p| {
            p.iter()
                .any(|v| v["provider"] == "ambient" && v["enabled"] == Value::Bool(true))
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_port(key: &str, id: &str) -> Port {
        Port {
            name: "Headphones".into(),
            key: Some(key.into()),
            id: id.into(),
            direct: false,
            trigger: true,
        }
    }
    #[test]
    fn only_a_unique_stable_key_can_select_a_device() {
        let mut list = vec![test_port("one", "1"), test_port("two", "2")];
        assert_eq!(resolve(&list, "two").unwrap().id, "2");
        assert!(resolve(&list, "Headphones").is_err());
        list[1].id = "12".into();
        assert_eq!(resolve(&list, "two").unwrap().id, "12");
        list.push(test_port("two", "7"));
        assert!(resolve(&list, "two").is_err());
        assert!(resolve(&list, "missing").is_err());
    }
}

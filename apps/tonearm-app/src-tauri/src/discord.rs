//! Optional desktop Rich Presence. Only talk to the local Discord client.
//! Keep title/artist, playback timing and the Tonearm PID off the server.
use std::{
    io,
    path::Path,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use crate::{AppState, history::Remembered};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::Notify,
    time::timeout,
};

const LIMIT: usize = 64 * 1024;
const WAIT: Duration = Duration::from_secs(3);
// Discord's public Rich Presence identifier. Keep it a string across the JS bridge.
const TONEARM_APPLICATION_ID: &str = "1588200116530061496";

fn default_application_id() -> &'static str {
    option_env!("TONEARM_DISCORD_APPLICATION_ID")
        .map(str::trim)
        .filter(|id| valid(id))
        .unwrap_or(TONEARM_APPLICATION_ID)
}

#[derive(Default, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Settings {
    enabled: bool,
    application_id: String,
}

pub(crate) struct Presence {
    settings: Mutex<Settings>,
    status: Mutex<&'static str>,
    wake: Notify,
}

impl Presence {
    pub(crate) fn load(dir: &Path) -> Self {
        let mut settings: Settings = std::fs::read(dir.join("discord.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if !valid(&settings.application_id) {
            // A missing or damaged preference must never enable sharing.
            settings.enabled = false;
            settings.application_id = default_application_id().into();
        }
        Self {
            settings: Mutex::new(settings),
            status: Mutex::new("waiting"),
            wake: Notify::new(),
        }
    }
    fn settings(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn report(&self, value: &'static str) {
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = value;
    }
    fn snapshot(&self) -> Value {
        let s = self.settings();
        let status = if s.enabled {
            *self.status.lock().unwrap_or_else(PoisonError::into_inner)
        } else {
            "disabled"
        };
        json!({
            "enabled": s.enabled,
            "applicationId": s.application_id,
            "defaultApplicationId": default_application_id(),
            "status": status,
        })
    }
}

fn valid(id: &str) -> bool {
    (15..=20).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u64>().is_ok_and(|n| n > 0)
}

#[tauri::command]
pub(crate) fn discord_get(state: tauri::State<'_, AppState>) -> Value {
    state.discord.snapshot()
}

#[tauri::command]
pub(crate) fn discord_set(
    state: tauri::State<'_, AppState>,
    enabled: bool,
    application_id: String,
) -> Result<Value, String> {
    let application_id = application_id.trim();
    let application_id = if application_id.is_empty() {
        default_application_id()
    } else {
        application_id
    };
    if !valid(application_id) {
        return Err("Enter the numeric Discord application ID.".into());
    }
    let next = Settings {
        enabled,
        application_id: application_id.into(),
    };
    let mut current = state
        .discord
        .settings
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    crate::save_json(&state.config_dir.join("discord.json"), &next)?;
    *current = next;
    drop(current);
    state.discord.report("waiting");
    state.discord.wake.notify_one();
    Ok(state.discord.snapshot())
}

#[cfg(unix)]
async fn connect(dir: &Path) -> io::Result<tokio::net::UnixStream> {
    use std::os::unix::fs::MetadataExt;
    let owner = std::fs::metadata(dir.join("discord.json"))?.uid();
    let mut paths = vec![];
    for root in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(std::path::PathBuf::from)
        .chain([std::path::PathBuf::from("/tmp")])
    {
        if !root.is_absolute() || paths.contains(&root) {
            continue;
        }
        paths.extend([
            root.clone(),
            root.join("app/com.discordapp.Discord"),
            root.join("snap.discord"),
        ]);
    }
    for root in paths {
        for i in 0..10 {
            if let Ok(stream) =
                tokio::net::UnixStream::connect(root.join(format!("discord-ipc-{i}"))).await
                && stream.peer_cred().is_ok_and(|p| p.uid() == owner)
            {
                return Ok(stream);
            }
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

#[cfg(windows)]
fn connect() -> io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    for i in 0..10 {
        if let Ok(stream) = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(format!(r"\\?\pipe\discord-ipc-{i}"))
        {
            return Ok(stream);
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

async fn write(w: &mut (impl AsyncWrite + Unpin), op: u32, v: &Value) -> io::Result<()> {
    let data = v.to_string();
    let len = u32::try_from(data.len()).map_err(|_| io::ErrorKind::InvalidData)?;
    timeout(WAIT, async {
        w.write_u32_le(op).await?;
        w.write_u32_le(len).await?;
        w.write_all(data.as_bytes()).await
    })
    .await?
}

async fn read(r: &mut (impl AsyncRead + Unpin)) -> io::Result<(u32, Value)> {
    let op = r.read_u32_le().await?;
    let n = r.read_u32_le().await? as usize;
    if n > LIMIT || !matches!(op, 1 | 3 | 4) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; n];
    r.read_exact(&mut data).await?;
    Ok((op, serde_json::from_slice(&data)?))
}

async fn handshake(stream: &mut (impl AsyncRead + AsyncWrite + Unpin), id: &str) -> io::Result<()> {
    write(stream, 0, &json!({"v":1,"client_id":id})).await?;
    let (op, reply) = read(stream).await?;
    if op != 1 || reply["evt"] != "READY" {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn text(input: &str) -> String {
    let mut out = input.trim().replace(char::is_control, " ");
    let mut end = out.len().min(128);
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    out.truncate(end);
    out
}

fn activity(track: &Remembered, start: u64) -> Value {
    let mut data = json!({"type":2,"details":text(&track.title),"state":text(&track.artist),"timestamps":{"start":start}});
    if track.duration_ms > 0 {
        data["timestamps"]["end"] = json!(start.saturating_add(track.duration_ms / 1000));
    }
    data
}

fn update(data: Value, seq: u64) -> Value {
    json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":data},"nonce":seq.to_string()})
}

#[derive(Default)]
struct Published {
    last: Option<(i64, u64)>,
    seq: u64,
}

impl Published {
    fn change(&mut self, track: Option<(Remembered, u64)>) -> Option<Value> {
        let next = track.as_ref().map(|(track, start)| (track.id, *start));
        match (self.last, next) {
            (None, None) => return None,
            (Some((a, t)), Some((b, u))) if a == b && t.abs_diff(u) < 4 => return None,
            _ => (),
        }
        self.last = next;
        self.seq = self.seq.wrapping_add(1);
        Some(update(
            track.map_or(Value::Null, |(track, start)| activity(&track, start)),
            self.seq,
        ))
    }
}

async fn session(s: &AppState, config: &Settings) -> io::Result<()> {
    #[cfg(unix)]
    let mut stream = timeout(WAIT, connect(&s.config_dir)).await??;
    #[cfg(windows)]
    let mut stream = connect()?;
    timeout(WAIT, handshake(&mut stream, &config.application_id)).await??;
    let (mut r, mut w) = tokio::io::split(stream);
    let mut published = Published::default();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut awaiting = None;
    loop {
        // Keep any partially read frame when the playback poll wins select.
        let frame = read(&mut r);
        tokio::pin!(frame);
        loop {
            tokio::select! {
                result=&mut frame=>{
                    let (op,value)=result?;
                    if op==3{write(&mut w,4,&value).await?;}
                    else if value["evt"]=="ERROR"{return Err(io::ErrorKind::PermissionDenied.into());}
                    else if op==1 && value["nonce"].as_str().and_then(|n|n.parse::<u64>().ok())==Some(published.seq){
                        awaiting=None;
                        s.discord.report(if published.last.is_some(){"active"}else{"connected"});
                    }
                    break;
                }
                ()=s.discord.wake.notified()=>(),
                _=tick.tick()=>(),
            }
            if s.discord.settings() != *config {
                if let Some(clear) = published.change(None) {
                    write(&mut w, 1, &clear).await?;
                }
                return Ok(());
            }
            if awaiting.is_some_and(|t: std::time::Instant| t.elapsed() > WAIT) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let track = if s.connect.mirroring() {
                None
            } else {
                s.history.presence()
            };
            if let Some(value) = published.change(track) {
                write(&mut w, 1, &value).await?;
                awaiting = Some(std::time::Instant::now());
            } else if published.last.is_none() && awaiting.is_none() {
                s.discord.report("connected");
            }
        }
    }
}

pub(crate) async fn run(s: AppState) {
    loop {
        let config = s.discord.settings();
        if !config.enabled {
            s.discord.wake.notified().await;
            continue;
        }
        s.discord.report("connecting");
        if let Err(e) = session(&s, &config).await {
            s.discord
                .report(if e.kind() == io::ErrorKind::PermissionDenied {
                    "rejected"
                } else {
                    "unavailable"
                });
            let _ = timeout(Duration::from_secs(15), s.discord.wake.notified()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_installs_have_a_ready_id_but_do_not_publish() {
        let dir = tempfile::tempdir().unwrap();
        let state = Presence::load(dir.path()).snapshot();
        assert_eq!(state["enabled"], false);
        assert_eq!(state["status"], "disabled");
        assert_eq!(state["applicationId"], state["defaultApplicationId"]);
        assert_eq!(state["applicationId"], default_application_id());
        assert!(valid(default_application_id()));
        assert!(!dir.path().join("discord.json").exists());
    }

    #[test]
    fn upgrades_preserve_custom_ids_and_consent_but_never_enable_a_broken_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("discord.json");
        let custom = "12345678901234567891";
        for enabled in [true, false] {
            crate::save_json(&path, &json!({"enabled":enabled,"applicationId":custom})).unwrap();
            let state = Presence::load(dir.path()).snapshot();
            assert_eq!(state["applicationId"], custom);
            assert_eq!(state["enabled"], enabled);
        }
        for invalid in ["", "oops", "99999999999999999999"] {
            crate::save_json(&path, &json!({"enabled":true,"applicationId":invalid})).unwrap();
            let state = Presence::load(dir.path()).snapshot();
            assert_eq!(state["applicationId"], default_application_id());
            assert_eq!(state["enabled"], false);
        }
    }

    #[tokio::test]
    async fn handshake_and_bounded_frames() {
        let (mut client, mut fake) = tokio::io::duplex(8192);
        let id = default_application_id();
        assert!(valid(id));
        let (ok, ()) = tokio::join!(handshake(&mut client, id), async {
            assert_eq!(fake.read_u32_le().await.unwrap(), 0);
            let mut data = vec![0; fake.read_u32_le().await.unwrap() as usize];
            fake.read_exact(&mut data).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&data).unwrap(),
                json!({"v":1,"client_id":id})
            );
            write(&mut fake, 1, &json!({"evt":"READY"})).await.unwrap();
        });
        ok.unwrap();
        fake.write_u32_le(1).await.unwrap();
        fake.write_u32_le(1_000_000).await.unwrap();
        assert!(read(&mut client).await.is_err());
    }

    #[test]
    fn sends_only_changes_and_clears_on_pause() {
        let song = Remembered {
            id: 45,
            title: "Ä".repeat(80),
            artist: "Test".into(),
            album: "private".into(),
            duration_ms: 120_000,
        };
        let mut status = Published::default();
        let frame = status.change(Some((song.clone(), 100))).unwrap();
        assert_eq!(frame["cmd"], "SET_ACTIVITY");
        assert_eq!(frame["args"]["activity"]["timestamps"]["end"], 220);
        assert_eq!(
            frame["args"]["activity"]["details"].as_str().unwrap().len(),
            128
        );
        assert!(!frame.to_string().contains("private"));
        assert!(status.change(Some((song.clone(), 101))).is_none());
        assert!(status.change(Some((song, 110))).is_some());
        assert!(status.change(None).unwrap()["args"]["activity"].is_null());
        assert!(status.change(None).is_none());
    }
}

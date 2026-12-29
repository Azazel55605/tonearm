//! An opt-in receiver, separate from the local queue. Only the matching
//! signed-in account may start it. The Sendspin client handles the Noise
//! session, clock filtering, jitter queue and reconnects.
use crate::{AppState, playback};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};
use syncspin_client::{self as client, AudioFrame, ClientConfig, Event, Identity, Sink};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_engine::{OutputRequest, OutputSession, Samples};

#[derive(Serialize, Deserialize, Clone)]
struct Saved {
    url: String,
    user: String,
    server_id: String,
    name: String,
    secret: String,
    enabled: bool,
}
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    enabled: bool,
    name: String,
    client_id: Option<String>,
    connected: bool,
    playing: bool,
    group_id: Option<String>,
    group: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    volume: u8,
    output: Option<String>,
    error: Option<String>,
}
#[derive(Default)]
struct State {
    saved: Option<Saved>,
    pin: Option<String>,
    revision: u64,
    status: Status,
}
pub struct Receiver {
    path: PathBuf,
    state: Mutex<State>,
    wake: Notify,
}
impl Receiver {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("sendspin.json");
        let saved = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok());
        let mut state = State::default();
        if let Some(value) = saved {
            state.install(value, None);
        }
        Self {
            path,
            state: Mutex::new(state),
            wake: Notify::new(),
        }
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    #[cfg(any(target_os = "android", target_os = "linux"))]
    pub fn group(&self) -> Option<String> {
        let state = self.lock();
        if state.status.connected {
            state.status.group_id.clone()
        } else {
            None
        }
    }
    pub fn enabled(&self) -> bool {
        self.lock().status.enabled
    }
    pub fn disable(&self) -> Result<(), String> {
        let mut state = self.lock();
        if let Some(mut saved) = state.saved.clone().filter(|v| v.enabled) {
            saved.enabled = false;
            state.install(saved.clone(), None);
            self.wake.notify_one();
            crate::save_json(&self.path, &saved)?;
        }
        Ok(())
    }
}
impl State {
    fn install(&mut self, saved: Saved, pin: Option<String>) {
        self.revision = self.revision.wrapping_add(1);
        self.status = Status {
            enabled: saved.enabled,
            name: saved.name.clone(),
            client_id: Identity::from_secret_base64(&saved.secret)
                .ok()
                .map(|k| k.public_base64()),
            ..Status::default()
        };
        self.pin = pin;
        self.saved = Some(saved);
    }
}
#[tauri::command]
pub fn sendspin_get(state: tauri::State<'_, AppState>) -> Status {
    state.sendspin.lock().status.clone()
}

fn address(url: &str) -> Result<String, String> {
    let base = url.strip_prefix("http://").ok_or(
        "For native Sendspin, use the server’s local HTTP address. The player socket uses Noise encryption.",
    )?;
    Ok(format!("ws://{}/sendspin", base.trim_end_matches('/')))
}

#[tauri::command]
pub async fn sendspin_configure(
    app: AppHandle,
    enabled: bool,
    name: String,
) -> Result<Status, String> {
    crate::blocking(app, move |s| {
        let receiver = &s.sendspin;
        if !enabled {
            receiver.disable()?;
            return Ok(receiver.lock().status.clone());
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
            return Err("Use a player name of 1–48 characters.".into());
        }
        let info = s
            .server
            .info()
            .filter(|i| !i.offline_mode)
            .ok_or("Connect to your server first.")?;
        address(&info.url)?;
        let revision = receiver.lock().revision;
        let server_id = s.server.get("sendspin")?["serverId"]
            .as_str()
            .ok_or("Update the Tonearm server.")?
            .to_owned();
        let secret = receiver
            .lock()
            .saved
            .as_ref()
            .filter(|v| v.user == info.username && v.server_id == server_id)
            .map_or_else(
                || Identity::generate().secret_base64(),
                |v| v.secret.clone(),
            );
        let identity = Identity::from_secret_base64(&secret).map_err(|e| e.to_string())?;
        let body = serde_json::json!({"type":"native","clientId":identity.public_base64()});
        let pin = s.server.send("POST", "sendspin", Some(&body))?["code"]
            .as_str()
            .map(str::to_owned);
        let mut state = receiver.lock();
        if state.revision != revision
            || !s.server.info().is_some_and(|i| {
                i.url == info.url && i.username == info.username && !i.offline_mode
            })
        {
            return Err("The connection changed. Try again.".into());
        }
        let saved = Saved {
            url: info.url,
            user: info.username,
            server_id,
            name: name.into(),
            secret,
            enabled,
        };
        crate::save_json(&receiver.path, &saved)?;
        state.install(saved, pin);
        let status = state.status.clone();
        drop(state);
        s.playback().send(tonearm_engine::Command::Stop);
        receiver.wake.notify_one();
        Ok(status)
    })
    .await
}

/// Public commands get status only. The identity secret stays in private app storage.
pub async fn serve(app: AppHandle) {
    let s = app.state::<AppState>();
    let receiver = &s.sendspin;
    loop {
        let config = {
            let state = receiver.lock();
            state
                .saved
                .clone()
                .filter(|v| v.enabled)
                .map(|v| (state.revision, v, state.pin.clone()))
        };
        let Some((revision, saved, pin)) = config else {
            let _ = app.emit("sendspin", &receiver.lock().status);
            receiver.wake.notified().await;
            continue;
        };
        let outcome = run(&app, &s, revision, &saved, pin.as_deref()).await;
        if !s.cast_system.active() && receiver.enabled() {
            crate::casting_system::publish_state(Some("stopped"), 0, None);
        }
        if let Err(error) = outcome {
            {
                let mut state = receiver.lock();
                if state.revision != revision {
                    continue;
                }
                state.status.connected = false;
                state.status.playing = false;
                state.status.error = Some(error.to_string());
                let _ = app.emit("sendspin", &state.status);
            }
            tokio::select! {()=tokio::time::sleep(Duration::from_secs(5))=>(),()=receiver.wake.notified()=>()}
        }
    }
}

fn available(s: &AppState, saved: &Saved) -> bool {
    s.server
        .info()
        .is_some_and(|i| i.url == saved.url && i.username == saved.user && !i.offline_mode)
        && s.cast_system
            .compatible_with(s.sendspin.lock().status.group_id.as_deref())
}
#[allow(clippy::too_many_lines)]
async fn run(
    app: &AppHandle,
    s: &AppState,
    revision: u64,
    saved: &Saved,
    pin: Option<&str>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        available(s, saved),
        "Waiting for the local server and output."
    );
    let identity = Identity::from_secret_base64(&saved.secret)?;
    let display = pin.map_or_else(
        || saved.name.clone(),
        |pin| format!("ta-{pin} {}", saved.name),
    );
    let mut config = ClientConfig::new(
        address(&saved.url).map_err(anyhow::Error::msg)?,
        display,
        identity,
    );
    config.strict_group_id = true;
    config.volume = 80;
    // The pinned server already applies both faders to this value. Preserve
    // the selected level through mute and unmute.
    config.volume_policy.threshold = 100;
    config.max_backoff = Duration::from_secs(10);
    let volume = Arc::new(AtomicU8::new(80));
    let device = s.playback().output().to_owned();
    let sink = DeviceSink {
        device: device.clone(),
        volume: volume.clone(),
        session: None,
    };
    let (_handle, mut events) = client::connect(config, Box::new(sink)).await?;
    let receiver = &s.sendspin;
    let mut check = tokio::time::interval(Duration::from_secs(1));
    let mut admitted = false;
    let mut mute = false;
    loop {
        let event = tokio::select! {
            ()=receiver.wake.notified()=>None,
            _=check.tick()=>None,
            next=events.next()=>Some(next.ok_or_else(||anyhow::anyhow!("Check the selected audio output and player pairing."))?)
        };
        if !available(s, saved) || s.playback().output() != device {
            anyhow::bail!("Waiting for the selected output and server.")
        }
        let mut state = receiver.lock();
        if state.revision != revision {
            return Ok(());
        }
        let Some(event) = event else { continue };
        if matches!(&event,Event::State(v) if v.group_id.is_some()) {
            state.pin = None;
        }
        let mut status = state.status.clone();
        drop(state);
        let local = !s.cast_system.active();
        match event {
            Event::Connected {
                server_id,
                encrypted,
            } => {
                anyhow::ensure!(
                    encrypted && server_id == saved.server_id,
                    "Sendspin server identity changed. Pair again."
                );
                admitted = true;
                status.error = None;
                status.output = Some(device.clone());
            }
            Event::Disconnected { .. } => {
                admitted = false;
                status.connected = false;
                status.playing = false;
                status.error = Some("Disconnected. Reconnecting…".into());
                status.group_id = None;
                if local {
                    crate::casting_system::publish_state(Some("stopped"), 0, None);
                }
            }
            Event::State(v) if admitted => {
                status.group_id = v.group_id.map(|id| format!("spin-{id}"));
                status.group = v.group_name;
                status.connected = status.group_id.is_some();
            }
            Event::Volume { applied, muted, .. } => {
                if let Some(value) = muted {
                    mute = value;
                }
                status.volume = if mute { 0 } else { applied };
                volume.store(status.volume, Ordering::Relaxed);
            }
            Event::StreamStart { .. } if admitted => {
                status.playing = true;
                if local {
                    crate::casting_system::publish_state(Some("playing"), 0, Some("sendspin"));
                }
            }
            Event::StreamEnd { .. } => {
                status.playing = false;
                if local {
                    crate::casting_system::publish_state(Some("paused"), 0, Some("sendspin"));
                }
            }
            Event::Track {
                title,
                artist,
                album,
                progress,
                ..
            } => {
                if local {
                    crate::casting_system::publish_state(
                        None,
                        progress.position_ms.unwrap_or_default(),
                        Some("sendspin"),
                    );
                }
                if local
                    && !title.is_empty()
                    && (status.title.as_ref() != Some(&title)
                        || status.artist.as_ref() != Some(&artist))
                {
                    #[cfg(target_os = "linux")]
                    crate::mpris::metadata(
                        app,
                        title.clone(),
                        artist.clone(),
                        album.clone(),
                        progress.duration_ms.unwrap_or_default(),
                        None,
                    );
                    #[cfg(target_os = "android")]
                    crate::android::cast_track(
                        &serde_json::json!({"title":title,"artist":{"name":artist},"album":{"name":album},"durationMs":progress.duration_ms}),
                    );
                }
                let _ = album;
                status.title = Some(title);
                status.artist = Some(artist);
            }
            _ => continue,
        }
        {
            let mut state = receiver.lock();
            if state.revision != revision {
                return Ok(());
            }
            state.status.clone_from(&status);
        }
        let _ = app.emit("sendspin", &status);
    }
}

struct DeviceSink {
    device: String,
    volume: Arc<AtomicU8>,
    session: Option<Box<dyn OutputSession>>,
}
impl Sink for DeviceSink {
    fn open(&mut self, format: client::AudioFormat) -> anyhow::Result<()> {
        anyhow::ensure!(
            format == client::AudioFormat::pcm(48000, 2, 16),
            "Unsupported Sendspin format"
        );
        #[cfg(target_os = "android")]
        crate::android::prepare().map_err(anyhow::Error::msg)?;
        let mut output = playback::open_output(&self.device);
        let session = output.open(OutputRequest {
            format: AudioFormat {
                sample_rate: 48000,
                channels: 2,
                bit_depth: 16,
                encoding: SampleEncoding::PcmInt,
            },
            exclusive: false,
        })?;
        let actual = session.accepted_format();
        anyhow::ensure!(
            actual.sample_rate == 48000 && actual.channels == 2,
            "Choose a 48 kHz stereo output"
        );
        self.session = Some(session);
        Ok(())
    }
    fn write(&mut self, frame: AudioFrame<'_>, _due: Instant) -> anyhow::Result<()> {
        let AudioFrame::Pcm(bytes) = frame else {
            anyhow::bail!("Expected PCM")
        };
        // Flush releases the device while idle. A bare stream/clear can
        // resume the same format without sending another stream/start.
        if self.session.is_none() {
            self.open(client::AudioFormat::pcm(48000, 2, 16))?;
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Output closed"))?;
        write_pcm(session.as_mut(), bytes, self.volume.load(Ordering::Relaxed))
    }
    fn pre_port_delay(&self) -> Duration {
        let delay = self
            .session
            .as_ref()
            .and_then(|s| {
                s.playback_delay_ms()
                    .or_else(|| s.buffer_status()?.queued_ms)
            })
            .unwrap_or_default();
        Duration::from_millis(delay.min(250))
    }
    fn flush(&mut self) -> anyhow::Result<()> {
        if let Some(mut s) = self.session.take() {
            s.flush()?;
        }
        Ok(())
    }
}

fn write_pcm(session: &mut dyn OutputSession, data: &[u8], volume: u8) -> anyhow::Result<()> {
    let f = session.accepted_format();
    let samples = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes([v[0], v[1]]));
    match f.encoding {
        SampleEncoding::PcmFloat => {
            let gain = f32::from(volume) / (32768.0 * 100.0);
            let block = samples.map(|v| f32::from(v) * gain).collect::<Vec<_>>();
            session.write(Samples::Float(&block))?;
        }
        SampleEncoding::PcmInt if (16..=32).contains(&f.bit_depth) => {
            let shift = f.bit_depth - 16;
            let block = samples
                .map(|v| i32::try_from(((i64::from(v) << shift) * i64::from(volume)) / 100))
                .collect::<Result<Vec<_>, _>>()?;
            session.write(Samples::Int(&block))?;
        }
        _ => anyhow::bail!("Expected a PCM output"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_engine::{AudioOutput, MemoryOutput};
    #[test]
    fn native_level_and_integer_alignment() {
        for bits in [16, 24, 32] {
            let mut out = MemoryOutput::new();
            let mut session = out
                .open(OutputRequest {
                    format: AudioFormat {
                        sample_rate: 48000,
                        channels: 2,
                        bit_depth: bits,
                        encoding: SampleEncoding::PcmInt,
                    },
                    exclusive: false,
                })
                .unwrap();
            write_pcm(session.as_mut(), &[0, 128, 0, 64], 50).unwrap();
            write_pcm(session.as_mut(), &[0, 128, 0, 64], 0).unwrap();
            assert_eq!(
                out.log().int,
                vec![-16384 << (bits - 16), 8192 << (bits - 16), 0, 0]
            );
        }
    }
}

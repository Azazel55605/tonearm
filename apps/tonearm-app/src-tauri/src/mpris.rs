//! Desktop media controls on Linux (MPRIS): media keys, the desktop's media
//! widget and `playerctl` show what plays and control the engine.
//!
//! A thread owns the controls. Engine events update the playback state; the
//! UI sends track details (`media_metadata`), and the cover is written to the
//! app's cache folder because the desktop shell can't read the server's
//! artwork, which needs the session token.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use tauri::Manager;
use tonearm_engine::Command;

use crate::AppState;
use crate::playback::PlayerEvent;

/// How far the arrows in some media widgets skip.
const SKIP: Duration = Duration::from_secs(10);

enum Msg {
    Metadata {
        title: String,
        artist: String,
        album: String,
        duration_ms: u64,
        cover: Option<PathBuf>,
    },
    State,
    Position,
}

static SENDER: OnceLock<Mutex<Sender<Msg>>> = OnceLock::new();
static PLAYING: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(true);
static POSITION_MS: AtomicU64 = AtomicU64::new(0);

fn send(m: Msg) {
    if let Some(tx) = SENDER.get() {
        let _ = tx.lock().unwrap_or_else(PoisonError::into_inner).send(m);
    }
}

/// Starts the controls. Failure (no session bus) only logs: the app works
/// without them.
pub fn start(app: &tauri::AppHandle) {
    let (tx, rx) = mpsc::channel::<Msg>();
    if SENDER.set(Mutex::new(tx)).is_err() {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("tonearm-mpris".into())
        .spawn(move || {
            let config = PlatformConfig {
                dbus_name: "tonearm",
                display_name: "Tonearm",
                hwnd: None,
            };
            let Ok(mut controls) = MediaControls::new(config) else {
                eprintln!("media controls unavailable (no D-Bus session?)");
                return;
            };
            let handle = app.clone();
            if controls.attach(move |e| control(&handle, e)).is_err() {
                eprintln!("media controls couldn't be attached");
                return;
            }
            let _ = controls.set_playback(MediaPlayback::Stopped);
            let mut last_cover: Option<PathBuf> = None;
            for msg in rx {
                match msg {
                    Msg::Metadata {
                        title,
                        artist,
                        album,
                        duration_ms,
                        cover,
                    } => {
                        let url = cover.as_ref().map(|p| format!("file://{}", p.display()));
                        let _ = controls.set_metadata(MediaMetadata {
                            title: Some(&title),
                            artist: Some(&artist),
                            album: Some(&album),
                            cover_url: url.as_deref(),
                            duration: (duration_ms > 0).then(|| Duration::from_millis(duration_ms)),
                        });
                        if let Some(old) = last_cover.take()
                            && Some(&old) != cover.as_ref()
                        {
                            let _ = std::fs::remove_file(old);
                        }
                        last_cover = cover;
                    }
                    Msg::State | Msg::Position => {
                        let progress = Some(MediaPosition(Duration::from_millis(
                            POSITION_MS.load(Ordering::Relaxed),
                        )));
                        let playback = if STOPPED.load(Ordering::Relaxed) {
                            MediaPlayback::Stopped
                        } else if PLAYING.load(Ordering::Relaxed) {
                            MediaPlayback::Playing { progress }
                        } else {
                            MediaPlayback::Paused { progress }
                        };
                        let _ = controls.set_playback(playback);
                    }
                }
            }
        });
}

/// What a media key or the desktop widget asks for, as an engine command.
fn command_for(e: &MediaControlEvent, playing: bool, position_ms: u64) -> Option<Command> {
    let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
    let seek_by = |dir: &SeekDirection, d: Duration| match dir {
        SeekDirection::Forward => position_ms.saturating_add(ms(d)),
        SeekDirection::Backward => position_ms.saturating_sub(ms(d)),
    };
    Some(match e {
        MediaControlEvent::Play => Command::Play,
        MediaControlEvent::Pause => Command::Pause,
        MediaControlEvent::Toggle => {
            if playing {
                Command::Pause
            } else {
                Command::Play
            }
        }
        MediaControlEvent::Next => Command::Next,
        MediaControlEvent::Previous => Command::Previous,
        MediaControlEvent::Stop => Command::Stop,
        MediaControlEvent::Seek(dir) => Command::Seek(seek_by(dir, SKIP)),
        MediaControlEvent::SeekBy(dir, d) => Command::Seek(seek_by(dir, *d)),
        MediaControlEvent::SetPosition(MediaPosition(d)) => Command::Seek(ms(*d)),
        _ => return None,
    })
}

fn control(app: &tauri::AppHandle, e: MediaControlEvent) {
    if matches!(e, MediaControlEvent::Raise) {
        let _ = crate::desktop::raise(app);
        return;
    }
    if matches!(e, MediaControlEvent::Quit) {
        app.exit(0);
        return;
    }
    let cmd = command_for(
        &e,
        PLAYING.load(Ordering::Relaxed),
        POSITION_MS.load(Ordering::Relaxed),
    );
    if let Some(c) = cmd {
        let state = app.state::<AppState>();
        if !state.cast_system.dispatch(&state, &c) {
            state.playback().send(c);
        }
    }
}

/// Follows engine events (called from the event forwarder).
pub fn event(e: &PlayerEvent) {
    match e {
        PlayerEvent::State { state } => {
            PLAYING.store(*state == "playing", Ordering::Relaxed);
            STOPPED.store(*state == "stopped", Ordering::Relaxed);
            send(Msg::State);
        }
        PlayerEvent::Track { .. } => {
            POSITION_MS.store(0, Ordering::Relaxed);
            send(Msg::Position);
        }
        PlayerEvent::Position { ms } => {
            let before = POSITION_MS.swap(*ms, Ordering::Relaxed);
            // Desktop widgets count on from the last report; only tell them
            // about jumps (seeks), not every tick.
            if ms.abs_diff(before) > 1500 {
                send(Msg::Position);
            }
        }
        _ => {}
    }
}

/// Sets the track details. The cover is fetched from the server and written
/// to the cache folder.
pub fn metadata(
    app: &tauri::AppHandle,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    artwork_id: Option<i64>,
) {
    let cover = artwork_id.and_then(|id| {
        let dir = app.path().app_cache_dir().ok()?;
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("cover-{id}.jpg"));
        if !path.exists() {
            let (bytes, _) = app.state::<AppState>().artwork(id, Some(512)).ok()?;
            std::fs::write(&path, bytes).ok()?;
        }
        Some(path)
    });
    send(Msg::Metadata {
        title,
        artist,
        album,
        duration_ms,
        cover,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_keys_map_to_engine_commands() {
        let toggle = MediaControlEvent::Toggle;
        assert_eq!(command_for(&toggle, true, 0), Some(Command::Pause));
        assert_eq!(command_for(&toggle, false, 0), Some(Command::Play));
        let back = MediaControlEvent::SeekBy(SeekDirection::Backward, Duration::from_secs(5));
        assert_eq!(command_for(&back, true, 3_000), Some(Command::Seek(0)));
        let fwd = MediaControlEvent::Seek(SeekDirection::Forward);
        assert_eq!(command_for(&fwd, true, 1_000), Some(Command::Seek(11_000)));
        let to = MediaControlEvent::SetPosition(MediaPosition(Duration::from_millis(42_500)));
        assert_eq!(command_for(&to, false, 0), Some(Command::Seek(42_500)));
        assert_eq!(
            command_for(&MediaControlEvent::SetVolume(0.5), true, 0),
            None
        );
    }
}

#[cfg(test)]
mod session_bus {
    use super::*;

    /// Publishes a player on the real session bus and reads it back with
    /// `busctl`. Needs a desktop session: `cargo test -- --ignored mpris_bus`.
    #[test]
    #[ignore = "needs a D-Bus session"]
    fn mpris_bus_shows_the_track() {
        let mut controls = MediaControls::new(PlatformConfig {
            dbus_name: "tonearm_test",
            display_name: "Tonearm test",
            hwnd: None,
        })
        .unwrap();
        controls.attach(|_| {}).unwrap();
        controls
            .set_metadata(MediaMetadata {
                title: Some("Copper Wire"),
                artist: Some("Lena Osk"),
                album: Some("Quiet Machinery"),
                ..Default::default()
            })
            .unwrap();
        controls
            .set_playback(MediaPlayback::Playing { progress: None })
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let out = std::process::Command::new("busctl")
            .args([
                "--user",
                "get-property",
                "org.mpris.MediaPlayer2.tonearm_test",
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
                "Metadata",
            ])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("Copper Wire"), "{text}");
        let status = std::process::Command::new("busctl")
            .args([
                "--user",
                "get-property",
                "org.mpris.MediaPlayer2.tonearm_test",
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
                "PlaybackStatus",
            ])
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&status.stdout).contains("Playing"));
    }
}

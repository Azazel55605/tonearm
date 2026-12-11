use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Listener, Manager};

const EMPTY: &str = "Nothing playing";

struct Tray {
    title: MenuItem<tauri::Wry>,
    play: MenuItem<tauri::Wry>,
    labels: Mutex<(String, bool)>,
}

#[derive(Deserialize)]
struct Track {
    title: String,
    artist: String,
}
#[derive(Deserialize)]
struct MiniState {
    track: Option<Track>,
    playing: bool,
}

fn title(title: &str, artist: &str) -> String {
    if artist.is_empty() {
        title.into()
    } else {
        format!("{title} — {artist}")
    }
}

impl Tray {
    fn set_title(&self, label: String) {
        let mut labels = self.labels.lock().unwrap_or_else(PoisonError::into_inner);
        if label == labels.0 {
            return;
        }
        labels.0.clone_from(&label);
        drop(labels);
        // Native menus treat '&' as a keyboard mnemonic.
        let _ = self.title.set_text(label.replace('&', "&&"));
    }

    fn set_playing(&self, playing: bool) {
        let mut labels = self.labels.lock().unwrap_or_else(PoisonError::into_inner);
        if labels.1 == playing {
            return;
        }
        labels.1 = playing;
        drop(labels);
        let _ = self.play.set_text(if playing { "Pause" } else { "Play" });
    }
}

pub(super) fn install(app: &tauri::AppHandle) -> tauri::Result<()> {
    let item = |id, label| MenuItem::with_id(app, id, label, true, None::<&str>);
    let heading = MenuItem::with_id(app, "track", EMPTY, false, None::<&str>)?;
    let play = item("playPause", "Play")?;
    let menu = Menu::with_items(
        app,
        &[
            &heading,
            &PredefinedMenuItem::separator(app)?,
            &play,
            &item("previous", "Previous")?,
            &item("next", "Next")?,
            &PredefinedMenuItem::separator(app)?,
            &item("mini", "Mini player")?,
            &item("show", "Show Tonearm")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quit Tonearm")?,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id("tonearm")
        .tooltip("Tonearm")
        .menu(&menu)
        .on_menu_event(|app, e| match e.id().as_ref() {
            action @ ("playPause" | "previous" | "next") => {
                let _ = app.emit_to("main", "mini-action", serde_json::json!({"type":action}));
            }
            "mini" => {
                let _ = super::show_mini(app);
            }
            "show" => {
                let _ = super::raise(app);
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    #[cfg(windows)]
    let builder = builder
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|icon, event| {
            use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let app = icon.app_handle();
                app.state::<super::Desktop>().placement.remember(rect);
                let _ = super::toggle(app);
            }
        });
    builder.build(app)?;
    app.manage(Tray {
        title: heading,
        play,
        labels: Mutex::new((EMPTY.into(), false)),
    });
    // Uses the main window's active player, including the receiver, rather than a
    // potentially idle local engine. Position-only updates never write to the menu.
    let handle = app.clone();
    app.listen("mini-state", move |event| {
        if let Ok(state) = serde_json::from_str::<MiniState>(event.payload()) {
            let tray = handle.state::<Tray>();
            tray.set_title(
                state
                    .track
                    .map_or_else(|| EMPTY.into(), |t| title(&t.title, &t.artist)),
            );
            tray.set_playing(state.playing);
        }
    });
    Ok(())
}

pub(crate) fn metadata(app: &tauri::AppHandle, song: &str, artist: &str) {
    if let Some(tray) = app.try_state::<Tray>() {
        tray.set_title(title(song, artist));
    }
}

//! The main webview owns the active local or cast queue, even when hidden.
//! Desktop controls show its state and send transport actions back to that window.
mod tray;
pub(super) use tray::metadata;
#[cfg(any(windows, test))]
mod flyout;
#[cfg(target_os = "linux")]
mod hyprland;
#[cfg(windows)]
mod windows;

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use tauri::{Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

const WIDTH: u32 = 360;
const INITIAL_HEIGHT: u32 = 164;
const MINI: &str = "mini";

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Corner {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Preferences {
    keep_running: bool,
    mini_corner: Corner,
}

struct Desktop {
    keep_running: AtomicBool,
    pinned: AtomicBool,
    blur: AtomicBool,
    #[cfg(target_os = "linux")]
    layer: Option<&'static tonearm_layer_shell::LayerShell>,
    #[cfg(windows)]
    placement: windows::Placement,
}

pub(super) fn requested_mini() -> bool {
    std::env::args_os().skip(1).any(|arg| arg == "--mini")
}

pub(super) fn init(app: &tauri::AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    let layer = tonearm_layer_shell::LayerShell::for_display();
    #[cfg(target_os = "linux")]
    let placement = if layer.is_some() { "layer" } else { "window" };
    #[cfg(windows)]
    let placement = "tray";
    app.manage(Desktop {
        keep_running: AtomicBool::new(true),
        pinned: AtomicBool::new(false),
        blur: AtomicBool::new(false),
        #[cfg(target_os = "linux")]
        layer,
        #[cfg(windows)]
        placement: windows::Placement::default(),
    });
    let url = format!("mini.html?placement={placement}&backdrop=none");
    let mini = WebviewWindowBuilder::new(app, MINI, WebviewUrl::App(url.into()))
        .title("Tonearm mini player")
        .inner_size(f64::from(WIDTH), f64::from(INITIAL_HEIGHT))
        .visible(false)
        .focused(false)
        .decorations(false)
        .transparent(true)
        .skip_taskbar(true)
        .always_on_top(true)
        .resizable(false)
        .shadow(false)
        .disable_drag_drop_handler()
        .browser_accelerator_keys(false)
        .zoom_hotkeys_enabled(false)
        .devtools(false)
        .on_page_load(|mini, page| {
            if page.event() == tauri::webview::PageLoadEvent::Finished {
                let blur = mini.state::<Desktop>().blur.load(Ordering::Relaxed);
                backdrop(&mini, blur);
            }
        })
        .build()?;
    super::tune_webview(&mini);
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;
        let gtk = mini.gtk_window()?;
        if let Some(api) = layer {
            api.configure(gtk.upcast_ref(), true, false);
        }
        gtk.set_size_request(WIDTH.cast_signed(), INITIAL_HEIGHT.cast_signed());
    }
    #[cfg(windows)]
    windows::material(&mini);
    tray::install(app)?;
    if requested_mini() {
        show_mini(app)?;
    }
    Ok(())
}

fn backdrop(mini: &WebviewWindow, blur: bool) {
    mini.state::<Desktop>().blur.store(blur, Ordering::Relaxed);
    let value = if blur { "blur" } else { "none" };
    // Keep the address and the page in sync without reloading playback or resetting focus.
    let _ = mini.eval(format!(
        "(() => {{
            document.documentElement.dataset.backdrop = '{value}';
            const url = new URL(location.href);
            if (url.searchParams.get('backdrop') !== '{value}') {{
                url.searchParams.set('backdrop', '{value}');
                history.replaceState(null, '', url);
            }}
        }})()"
    ));
}

/// Tells the mini player page whether it is on screen, so the cover glow only
/// streams visualizer frames while someone can see it.
fn shown(app: &tauri::AppHandle, visible: bool) {
    use tauri::Emitter;
    let _ = app.emit_to(MINI, "mini-visible", visible);
}

pub(super) fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let Some(desktop) = window.try_state::<Desktop>() else {
        return;
    };
    match (window.label(), event) {
        ("visualizer", WindowEvent::Destroyed) => {
            if let Some(s) = window.try_state::<crate::AppState>() {
                s.visualizer.close("visualizer");
            }
        }
        ("main", WindowEvent::CloseRequested { api, .. }) => {
            if desktop.keep_running.load(Ordering::Relaxed) {
                api.prevent_close();
                let _ = window.hide();
            } else {
                // The hidden mini window would otherwise keep the process alive.
                window.app_handle().exit(0);
            }
        }
        (MINI, WindowEvent::CloseRequested { api, .. }) => {
            api.prevent_close();
            let _ = window.hide();
            shown(window.app_handle(), false);
        }
        (MINI, WindowEvent::Focused(false)) if !desktop.pinned.load(Ordering::Relaxed) => {
            let _ = window.hide();
            shown(window.app_handle(), false);
        }
        _ => {}
    }
}

#[tauri::command]
pub(super) fn desktop_prefs(app: tauri::AppHandle, prefs: Preferences) -> Result<(), String> {
    let desktop = app
        .try_state::<Desktop>()
        .ok_or("Desktop controls aren't ready yet.")?;
    desktop
        .keep_running
        .store(prefs.keep_running, Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    if let Some(layer) = desktop.layer {
        use gtk::prelude::*;
        let gtk = mini(&app).map_err(err)?.gtk_window().map_err(err)?;
        let right = matches!(prefs.mini_corner, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(prefs.mini_corner, Corner::BottomLeft | Corner::BottomRight);
        layer.set_corner(gtk.upcast_ref(), right, bottom);
    }
    #[cfg(windows)]
    let _ = prefs.mini_corner;
    Ok(())
}

fn err(e: tauri::Error) -> String {
    e.to_string()
}

fn mini(app: &tauri::AppHandle) -> tauri::Result<WebviewWindow> {
    app.get_webview_window(MINI)
        .ok_or(tauri::Error::WindowNotFound)
}

pub(super) fn raise(app: &tauri::AppHandle) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;
    window.show()?;
    window.unminimize()?;
    window.set_focus()
}

fn show_mini(app: &tauri::AppHandle) -> tauri::Result<()> {
    let mini = mini(app)?;
    #[cfg(windows)]
    app.state::<Desktop>().placement.position(&mini)?;
    #[cfg(target_os = "linux")]
    if app.state::<Desktop>().layer.is_some() {
        hyprland::refresh_backdrop(&mini);
    }
    mini.show()?;
    shown(app, true);
    mini.set_focus()
}

fn toggle(app: &tauri::AppHandle) -> tauri::Result<()> {
    let window = mini(app)?;
    if window.is_visible()? {
        window.hide()?;
        shown(app, false);
        Ok(())
    } else {
        show_mini(app)
    }
}

/// Construct on demand. A second request raises the same resizable window.
#[tauri::command]
pub(super) async fn visualizer_show(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(existing) = app.get_webview_window("visualizer") {
        existing.unminimize().map_err(err)?;
        existing.show().map_err(err)?;
        return existing.set_focus().map_err(err);
    }
    let win = WebviewWindowBuilder::new(
        &app,
        "visualizer",
        WebviewUrl::App("visualizer.html".into()),
    )
    .title("Tonearm visualizer")
    .inner_size(900., 540.)
    .min_inner_size(380., 320.)
    .disable_drag_drop_handler()
    .browser_accelerator_keys(false)
    .zoom_hotkeys_enabled(false)
    .devtools(false)
    .build()
    .map_err(err)?;
    super::tune_webview(&win);
    Ok(())
}

#[tauri::command]
pub(super) fn main_show(app: tauri::AppHandle) -> Result<(), String> {
    raise(&app).map_err(err)
}
#[tauri::command]
pub(super) fn mini_show(app: tauri::AppHandle) -> Result<(), String> {
    show_mini(&app).map_err(err)
}
#[tauri::command]
pub(super) fn mini_toggle(app: tauri::AppHandle) -> Result<(), String> {
    toggle(&app).map_err(err)
}
#[tauri::command]
pub(super) fn mini_hide(app: tauri::AppHandle) -> Result<(), String> {
    mini(&app).and_then(|w| w.hide()).map_err(err)?;
    shown(&app, false);
    Ok(())
}
/// Whether the mini player is on screen; `mini-visible` reports changes.
#[tauri::command]
pub(super) fn mini_visible(app: tauri::AppHandle) -> bool {
    mini(&app).and_then(|w| w.is_visible()).unwrap_or(false)
}
#[tauri::command]
pub(super) fn mini_pin(app: tauri::AppHandle, pinned: bool) {
    app.state::<Desktop>()
        .pinned
        .store(pinned, Ordering::Relaxed);
}
#[tauri::command]
pub(super) fn mini_resize(app: tauri::AppHandle, height: u32) -> Result<(), String> {
    // The page can report zero before its first layout.
    if height == 0 {
        return Ok(());
    }
    let height = height.clamp(1, 1200);
    let window = mini(&app).map_err(err)?;
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;
        // An undecorated, nonresizable GTK window otherwise bottoms out at its
        // natural size (200 px on X11), leaving a gap below the empty player.
        let gtk = window.gtk_window().map_err(err)?;
        gtk.set_size_request(WIDTH.cast_signed(), height.cast_signed());
        gtk.resize(1, 1);
    }
    #[cfg(windows)]
    {
        window
            .set_size(tauri::LogicalSize::new(WIDTH, height))
            .map_err(err)?;
        app.state::<Desktop>()
            .placement
            .resize(&window, height)
            .map_err(err)?;
    }
    Ok(())
}

pub(super) fn activate(app: &tauri::AppHandle, args: &[String]) {
    let only_mini = args.iter().skip(1).any(|a| a == "--mini");
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = if only_mini {
            toggle(&handle)
        } else {
            raise(&handle)
        };
    });
}

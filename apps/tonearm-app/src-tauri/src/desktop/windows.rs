use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};

use tauri::{Manager, PhysicalRect, Rect, WebviewWindow};

/// The latest icon rectangle is also used when the user opens the flyout from Settings.
pub(super) struct Placement {
    last: Mutex<Option<Rect>>,
    height: AtomicU32,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            last: Mutex::default(),
            height: AtomicU32::new(super::INITIAL_HEIGHT),
        }
    }
}

impl Placement {
    pub(super) fn remember(&self, rect: Rect) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(rect);
    }

    pub(super) fn resize(&self, window: &WebviewWindow, height: u32) -> tauri::Result<()> {
        self.height.store(height, Ordering::Relaxed);
        if window.is_visible()? {
            self.position(window)?;
        }
        Ok(())
    }

    pub(super) fn position(&self, window: &WebviewWindow) -> tauri::Result<()> {
        let icon = window
            .app_handle()
            .tray_by_id("tonearm")
            .and_then(|tray| tray.rect().ok())
            .flatten()
            .or(*self.last.lock().unwrap_or_else(PoisonError::into_inner));
        let scale = window.scale_factor()?;
        let icon = icon.map(|r| PhysicalRect {
            position: r.position.to_physical::<i32>(scale),
            size: r.size.to_physical::<u32>(scale),
        });
        let monitor = if let Some(icon) = &icon {
            window.monitor_from_point(f64::from(icon.position.x), f64::from(icon.position.y))?
        } else {
            None
        };
        let Some(monitor) = monitor.or(window.primary_monitor()?) else {
            return Ok(());
        };
        let scale = monitor.scale_factor();
        let size = tauri::LogicalSize::new(super::WIDTH, self.height.load(Ordering::Relaxed))
            .to_physical::<i32>(scale);
        let gap = tauri::LogicalSize::new(8, 8)
            .to_physical::<i32>(scale)
            .height;
        window.set_position(super::flyout::origin(monitor.work_area(), icon, size, gap))
    }
}

pub(super) fn material(mini: &WebviewWindow) {
    // Tauri's set_effects discards the OS error and selects only the first effect.
    // Use the same backend directly so Win10 can fall through from Mica to Acrylic.
    if window_vibrancy::apply_mica(mini, None)
        .or_else(|_| window_vibrancy::apply_acrylic(mini, None))
        .is_ok()
    {
        super::backdrop(mini, true);
    }
}

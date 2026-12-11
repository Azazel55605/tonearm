//! GTK3 layer surfaces for the Linux mini player. The compositor protocol and
//! system library are optional. The only unsafe code binds the documented C
//! ABI of libgtk-layer-shell.so.0 and operates on live, main-thread GTK objects.
#![cfg(target_os = "linux")]
#![allow(unsafe_code)]

use std::ffi::{c_char, c_int};
use std::sync::OnceLock;

use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use libloading::Library;

type Window = *mut gtk::ffi::GtkWindow;

#[derive(Debug)]
pub struct LayerShell {
    supported: unsafe extern "C" fn() -> c_int,
    init: unsafe extern "C" fn(Window),
    namespace: unsafe extern "C" fn(Window, *const c_char),
    layer: unsafe extern "C" fn(Window, c_int),
    anchor: unsafe extern "C" fn(Window, c_int, c_int),
    margin: unsafe extern "C" fn(Window, c_int, c_int),
    keyboard: unsafe extern "C" fn(Window, c_int),
    // GTK installs hooks from this library. Keep them loaded for the process lifetime.
    _library: Library,
}

impl LayerShell {
    /// Returns the adapter only on the GTK thread and a supporting display.
    pub fn for_display() -> Option<&'static Self> {
        static API: OnceLock<Option<LayerShell>> = OnceLock::new();
        if !gtk::is_initialized_main_thread() {
            return None;
        }
        let api = API.get_or_init(|| Self::load().ok()).as_ref()?;
        // SAFETY: queried after GTK initialized its default display.
        (unsafe { (api.supported)() } != 0).then_some(api)
    }

    fn load() -> Result<Self, libloading::Error> {
        // SAFETY: signatures and enum values match the GTK3 soname's gtk-layer-shell.h.
        unsafe {
            let lib = Library::new("libgtk-layer-shell.so.0")?;
            Ok(Self {
                supported: *lib.get(b"gtk_layer_is_supported\0")?,
                init: *lib.get(b"gtk_layer_init_for_window\0")?,
                namespace: *lib.get(b"gtk_layer_set_namespace\0")?,
                layer: *lib.get(b"gtk_layer_set_layer\0")?,
                anchor: *lib.get(b"gtk_layer_set_anchor\0")?,
                margin: *lib.get(b"gtk_layer_set_margin\0")?,
                keyboard: *lib.get(b"gtk_layer_set_keyboard_mode\0")?,
                _library: lib,
            })
        }
    }

    /// Assign the role before the window is mapped for the first time.
    pub fn configure(&self, window: &gtk::Window, right: bool, bottom: bool) {
        debug_assert!(!window.is_mapped());
        if window.is_realized() {
            window.unrealize();
        }
        let ptr = window.to_glib_none().0;
        // SAFETY: GTK owns this live, unmapped window and the namespace is static.
        unsafe {
            (self.init)(ptr);
            (self.namespace)(ptr, c"tonearm-mini".as_ptr());
            (self.layer)(ptr, 2); // GTK_LAYER_SHELL_LAYER_TOP
            (self.keyboard)(ptr, 2); // GTK_LAYER_SHELL_KEYBOARD_MODE_ON_DEMAND
        }
        self.set_corner(window, right, bottom);
    }

    /// Select two edges, clearing both the anchors and margins of the other two.
    pub fn set_corner(&self, window: &gtk::Window, right: bool, bottom: bool) {
        let ptr = window.to_glib_none().0;
        // GtkLayerShellEdge order is left, right, top, bottom.
        for (edge, enabled) in [(0, !right), (1, right), (2, !bottom), (3, bottom)] {
            // SAFETY: the GTK handle is borrowed on its owning thread.
            unsafe {
                (self.anchor)(ptr, edge, i32::from(enabled));
                (self.margin)(ptr, edge, if enabled { 12 } else { 0 });
            }
        }
    }
}

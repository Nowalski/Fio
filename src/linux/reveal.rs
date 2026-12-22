//! "Show file in folder": asks the file manager over D-Bus
//! (`org.freedesktop.FileManager1`, which Nautilus, Dolphin, Nemo, Caja,
//! Thunar and others provide) to open the folder with the file selected.
//! Without one, opens the folder itself. On a Mac, Finder does it.
use super::ffi::*;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

/// A `file://` URI for `path`, escaped by GLib.
fn uri(path: &Path) -> Option<CString> {
    let name = CString::new(path.as_os_str().as_bytes()).ok()?;
    unsafe {
        let mut err = null_mut();
        let raw = g_filename_to_uri(name.as_ptr(), std::ptr::null(), &mut err);
        if !err.is_null() {
            g_error_free(err);
        }
        if raw.is_null() {
            return None;
        }
        let out = CStr::from_ptr(raw).to_owned();
        g_free(raw.cast());
        Some(out)
    }
}

pub fn uri_text(path: &Path) -> String {
    uri(path)
        .and_then(|u| u.into_string().ok())
        .unwrap_or_default()
}

/// Returns false when neither the file manager nor the folder opened.
pub fn show(file: &Path, window: Ptr) -> bool {
    #[cfg(target_os = "macos")]
    if let Ok(mut finder) = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(file)
        .spawn()
    {
        // Reap it, so no finished process lingers.
        std::thread::spawn(move || finder.wait());
        return true;
    }
    let Some(file_uri) = uri(file) else {
        return false;
    };
    #[cfg(target_os = "linux")]
    if select(&file_uri) {
        return true;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = &file_uri;
    let Some(folder) = file.parent().and_then(uri) else {
        return false;
    };
    unsafe { gtk_show_uri_on_window(window, folder.as_ptr(), 0, null_mut()) != 0 }
}

#[cfg(target_os = "linux")]
fn select(file_uri: &CStr) -> bool {
    unsafe {
        let mut err = null_mut();
        // G_BUS_TYPE_SESSION
        let bus = g_bus_get_sync(2, null_mut(), &mut err);
        if !err.is_null() {
            g_error_free(err);
        }
        if bus.is_null() {
            return false;
        }
        let items = [file_uri.as_ptr(), std::ptr::null()];
        let args = g_variant_new(c"(^ass)".as_ptr(), items.as_ptr(), c"".as_ptr());
        let mut err = null_mut();
        let reply = g_dbus_connection_call_sync(
            bus,
            c"org.freedesktop.FileManager1".as_ptr(),
            c"/org/freedesktop/FileManager1".as_ptr(),
            c"org.freedesktop.FileManager1".as_ptr(),
            c"ShowItems".as_ptr(),
            args,
            c"()".as_ptr() as Ptr,
            0,
            5000,
            null_mut(),
            &mut err,
        );
        if !err.is_null() {
            g_error_free(err);
        }
        g_object_unref(bus);
        if reply.is_null() {
            return false;
        }
        g_variant_unref(reply);
        true
    }
}

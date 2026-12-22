//! Copy the current frame to the clipboard as an image.
use super::ffi::*;

/// Hands a copied frame to the desktop's clipboard manager before Fio
/// quits. GTK does this only when gtk_main returns, which Fio's own loop
/// never calls. Nothing happens if Fio doesn't own the clipboard.
pub fn keep() {
    unsafe {
        gtk_clipboard_store(gtk_clipboard_get(gdk_atom_intern(c"CLIPBOARD".as_ptr(), 0)));
    }
}

/// Puts plain text on the clipboard.
pub fn copy_text(text: &str) {
    let text = std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default();
    unsafe {
        let clipboard = gtk_clipboard_get(gdk_atom_intern(c"CLIPBOARD".as_ptr(), 0));
        gtk_clipboard_set_text(clipboard, text.as_ptr(), -1);
    }
}

/// Puts tightly packed BGR0 rows on the clipboard. Cairo's RGB24 is the
/// same byte order on little-endian machines, which every supported one is.
pub fn copy_frame(w: usize, h: usize, bgr0: &[u8]) -> Result<(), String> {
    let failed = || "Couldn't copy the frame.".to_string();
    let (Ok(wi), Ok(hi)) = (i32::try_from(w), i32::try_from(h)) else {
        return Err(failed());
    };
    if bgr0.len() != w * h * 4 || cfg!(target_endian = "big") {
        return Err(failed());
    }
    unsafe {
        let surface = cairo_image_surface_create(1, wi, hi);
        if surface.is_null() || cairo_surface_status(surface) != 0 {
            if !surface.is_null() {
                cairo_surface_destroy(surface);
            }
            return Err(failed());
        }
        cairo_surface_flush(surface);
        let data = cairo_image_surface_get_data(surface).cast::<u8>();
        let stride = cairo_image_surface_get_stride(surface) as usize;
        if data.is_null() || stride < w * 4 {
            cairo_surface_destroy(surface);
            return Err(failed());
        }
        for (y, row) in bgr0.chunks_exact(w * 4).enumerate() {
            std::ptr::copy_nonoverlapping(row.as_ptr(), data.add(y * stride), w * 4);
        }
        cairo_surface_mark_dirty(surface);
        let pixbuf = gdk_pixbuf_get_from_surface(surface, 0, 0, wi, hi);
        cairo_surface_destroy(surface);
        if pixbuf.is_null() {
            return Err(failed());
        }
        let clipboard = gtk_clipboard_get(gdk_atom_intern(c"CLIPBOARD".as_ptr(), 0));
        gtk_clipboard_set_image(clipboard, pixbuf);
        g_object_unref(pixbuf);
    }
    Ok(())
}

//! Quartz hooks for the shared GTK/libmpv desktop. This is a local
//! Homebrew-linked build, not a standalone, signed or notarized download.
use libloading::os::unix::Library;
use std::ffi::{c_char, c_void};

pub fn open_mpv() -> Result<Library, String> {
    // libmpv is loaded at runtime. Pin the major ABI and use an absolute
    // package-manager path; never dlopen a bare name from a media directory.
    const MPV: &str = concat!(env!("FIO_MAC_BREW"), "/opt/mpv/lib/libmpv.2.dylib");
    // SAFETY: the development package requires a trusted Homebrew installation.
    // The caller validates the API and owns Library for all symbol lifetimes.
    unsafe { Library::new(MPV) }
        .map_err(|e| format!("Fio needs a matching Homebrew mpv installation ({MPV}): {e}"))
}

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    pub fn glGetIntegerv(param: u32, value: *mut i32);
    pub fn glBindFramebuffer(target: u32, framebuffer: u32);
    // Smoke tests only: inspect the synthetic frame in GTK's current FBO.
    // Normal playback never pays for a synchronous CPU readback.
    pub(super) fn glReadPixels(
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        data: *mut c_void,
    );
}

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// GtkGLArea supplies a current Quartz GL context. The OpenGL framework
/// is linked above, so its entry points remain loaded for the whole process.
///
/// # Safety
/// Called only from libmpv with a valid NUL-terminated GL symbol name.
/// Unknown entry points return null, which the renderer can handle.
pub unsafe extern "C" fn get_proc(_: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    // Darwin <dlfcn.h>: RTLD_DEFAULT is (void *) -2. dlsym does not need
    // the leading underscore used internally by Mach-O.
    let default_handle = (-2_isize) as *mut c_void;
    unsafe { dlsym(default_handle, name) }
}

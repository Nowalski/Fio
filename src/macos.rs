//! Quartz hooks for the shared GTK/libmpv desktop. Development mode uses
//! trusted local Homebrew. The portable variant requires an audited app.
use libloading::os::unix::Library;
use std::ffi::{c_char, c_void};
#[cfg(any(fio_macos_portable, test))]
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[cfg(any(fio_macos_portable, test))]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeReceipt {
    schema: String,
    version: String,
    architecture: String,
    libmpv: String,
}

#[cfg(any(fio_macos_portable, test))]
fn bundle_libmpv(exe: &Path, version: &str, architecture: &str) -> Result<PathBuf, String> {
    const LIBRARY: &str = "libmpv.2.dylib";
    let contents = exe
        .parent()
        .filter(|p| p.ends_with("MacOS"))
        .and_then(Path::parent)
        .filter(|p| p.ends_with("Contents"))
        .filter(|p| {
            p.parent()
                .and_then(Path::extension)
                .is_some_and(|v| v == "app")
        })
        .ok_or("Open the packaged Fio.app, not the executable by itself.")?;
    let contents = contents
        .canonicalize()
        .map_err(|_| "Fio.app is not accessible.")?;
    let regular = |path: &Path| -> Result<PathBuf, String> {
        if !fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file()) {
            return Err(
                "Fio.app is missing a runtime file. Replace the complete app bundle.".into(),
            );
        }
        let resolved = path
            .canonicalize()
            .map_err(|_| "Could not validate the bundle runtime.")?;
        if !resolved.starts_with(&contents) {
            return Err("Fio.app runtime must stay inside its app bundle.".into());
        }
        Ok(resolved)
    };
    let file = regular(&contents.join("Resources/runtime-receipt.json"))?;
    let mut bytes = Vec::new();
    fs::File::open(&file)
        .and_then(|f| f.take(4097).read_to_end(&mut bytes))
        .map_err(|_| "Could not read the Fio.app runtime receipt.")?;
    if bytes.len() > 4096 {
        return Err("Unrecognized Fio.app runtime receipt.".into());
    }
    let receipt: RuntimeReceipt =
        serde_json::from_slice(&bytes).map_err(|_| "Unrecognized Fio.app runtime receipt.")?;
    if receipt.schema != "fio-macos-runtime-closure-v1"
        || receipt.version != version
        || receipt.architecture != architecture
        || receipt.libmpv != "Contents/Frameworks/libmpv.2.dylib"
    {
        return Err("Fio.app and its media runtime do not match.".into());
    }
    // The receipt cannot redirect this path. Code signing and the release
    // archive's complete SHA and source lock are verified separately.
    regular(&contents.join("Frameworks").join(LIBRARY))
}

#[cfg(fio_macos_portable)]
pub fn open_mpv() -> Result<Library, String> {
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let exe = std::env::current_exe().map_err(|_| "Could not locate Fio.app.")?;
    let local = bundle_libmpv(&exe, env!("FIO_BUILD_VERSION"), arch)?;
    // SAFETY: this path stays inside the identified app bundle; actual
    // signatures and dependency closure are release gates, not inferred.
    unsafe { Library::new(local) }
        .map_err(|e| format!("Couldn't load Fio.app's packaged media runtime: {e}"))
}

#[cfg(not(fio_macos_portable))]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_lookup_fails_closed_and_never_follows_receipt_paths() {
        let root = std::env::temp_dir().join(format!("fio-mac-portable-{}", std::process::id()));
        let app = root.join("Fio.app/Contents");
        for dir in ["MacOS", "Resources", "Frameworks"] {
            fs::create_dir_all(app.join(dir)).unwrap();
        }
        let exe = app.join("MacOS/FioPlayer");
        let receipt = app.join("Resources/runtime-receipt.json");
        let lib = app.join("Frameworks/libmpv.2.dylib");
        fs::write(&lib, b"test path only, not executable code").unwrap();
        assert!(bundle_libmpv(&exe, "0.1.6", "arm64").is_err());
        let good = serde_json::json!({"schema":"fio-macos-runtime-closure-v1","version":"0.1.6","architecture":"arm64","libmpv":"Contents/Frameworks/libmpv.2.dylib"});
        fs::write(&receipt, good.to_string()).unwrap();
        assert_eq!(
            bundle_libmpv(&exe, "0.1.6", "arm64").unwrap(),
            lib.canonicalize().unwrap()
        );
        assert!(bundle_libmpv(&exe, "0.1.6", "x86_64").is_err());
        let mut redirected = good.clone();
        redirected["libmpv"] = "../external-runtime.dylib".into();
        fs::write(&receipt, redirected.to_string()).unwrap();
        assert!(bundle_libmpv(&exe, "0.1.6", "arm64").is_err());
        fs::write(&receipt, good.to_string()).unwrap();
        fs::remove_file(&lib).unwrap();
        std::os::unix::fs::symlink("/usr/lib/libSystem.B.dylib", &lib).unwrap();
        assert!(bundle_libmpv(&exe, "0.1.6", "arm64").is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

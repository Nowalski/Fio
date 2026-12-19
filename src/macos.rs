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

/// The standalone app carries GTK's data, GdkPixbuf's loaders and a
/// fontconfig setup in its own bundle. Point the libraries at them before
/// any GTK or GLib code runs, while the process is still single-threaded.
#[cfg(fio_macos_portable)]
pub fn prepare() {
    let Some(contents) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok())
        .and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()))
        .filter(|c| c.ends_with("Contents"))
    else {
        return;
    };
    let resources = contents.join("Resources");
    let frameworks = contents.join("Frameworks");
    let mut vars: Vec<(&str, PathBuf)> = vec![
        ("XDG_DATA_DIRS", resources.join("share")),
        (
            "GSETTINGS_SCHEMA_DIR",
            resources.join("share/glib-2.0/schemas"),
        ),
        ("GTK_DATA_PREFIX", resources.clone()),
        ("GTK_EXE_PREFIX", resources.clone()),
        ("FONTCONFIG_PATH", resources.join("etc/fonts")),
        ("FONTCONFIG_FILE", resources.join("etc/fonts/fonts.conf")),
        // No GIO modules ship with the app; never load the build machine's.
        ("GIO_MODULE_DIR", frameworks.join("gio-modules")),
    ];
    if let Some(cache) = pixbuf_cache(&resources, &frameworks) {
        vars.push(("GDK_PIXBUF_MODULE_FILE", cache));
    }
    for (key, value) in vars {
        // SAFETY: called first thing in main, before any thread exists.
        unsafe { std::env::set_var(key, value) };
    }
}

/// GdkPixbuf's loader cache must hold absolute paths, so the bundled
/// template is filled in with this copy's location and written to the
/// user's cache folder.
#[cfg(fio_macos_portable)]
fn pixbuf_cache(resources: &Path, frameworks: &Path) -> Option<PathBuf> {
    let template =
        fs::read_to_string(resources.join("lib/gdk-pixbuf-2.0/loaders.cache.in")).ok()?;
    let filled = fill_pixbuf_cache(&template, frameworks)?;
    let dir =
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches/io.github.nowalski.Fio");
    fs::create_dir_all(&dir).ok()?;
    let mut hash = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&filled, &mut hash);
    let path = dir.join(format!(
        "pixbuf-loaders-{:016x}.cache",
        std::hash::Hasher::finish(&hash)
    ));
    if fs::read_to_string(&path).ok().as_deref() != Some(filled.as_str()) {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, &filled).ok()?;
        fs::rename(&tmp, &path).ok()?;
    }
    Some(path)
}

#[cfg(any(fio_macos_portable, test))]
fn fill_pixbuf_cache(template: &str, frameworks: &Path) -> Option<String> {
    // The cache quotes paths C-style.
    let dir = frameworks
        .to_str()?
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    Some(template.replace("@FIO_FRAMEWORKS@", &dir))
}

#[cfg(not(fio_macos_portable))]
pub fn prepare() {}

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
    fn pixbuf_cache_points_at_this_copy_and_quotes_it() {
        let t = "\"@FIO_FRAMEWORKS@/libpixbufloader_svg.so\"\n\"svg\" 6 \"gdk-pixbuf\"\n";
        let got =
            fill_pixbuf_cache(t, Path::new("/Apps/My \"Fio\".app/Contents/Frameworks")).unwrap();
        assert!(got.starts_with(
            "\"/Apps/My \\\"Fio\\\".app/Contents/Frameworks/libpixbufloader_svg.so\"\n"
        ));
        assert!(got.ends_with("\"svg\" 6 \"gdk-pixbuf\"\n"));
    }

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

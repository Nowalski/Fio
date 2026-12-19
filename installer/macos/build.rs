//! Native build inputs for Fio's macOS development bundle. No downloads,
//! package-manager calls, or code signing occur during a Cargo build.
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub fn configure([major, minor, patch]: [u16; 3]) {
    println!("cargo:rustc-env=FIO_MAC_BUNDLE_BUILD={major}.{minor}.{patch}");
    let prefix = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "/opt/homebrew",
        Ok("x86_64") => "/usr/local",
        _ => panic!("Fio macOS requires an arm64 or x86_64 target."),
    };
    println!("cargo:rustc-check-cfg=cfg(fio_macos_portable)");
    println!("cargo:rerun-if-env-changed=FIO_MAC_PORTABLE");
    println!("cargo:rerun-if-env-changed=FIO_MAC_PORTABLE_LINK_LIB");
    match env::var("FIO_MAC_PORTABLE").as_deref() {
        Ok("1") => {
            let libs = PathBuf::from(
                env::var_os("FIO_MAC_PORTABLE_LINK_LIB")
                    .expect("Point this at an audited native macOS link-library directory."),
            );
            assert!(
                libs.is_absolute() && libs.is_dir(),
                "Use an existing absolute link-library directory."
            );
            let libs = libs
                .canonicalize()
                .expect("Resolve the audited library directory.");
            assert!(
                !["/opt/homebrew", "/usr/local"]
                    .iter()
                    .any(|p| libs.starts_with(Path::new(p))),
                "The portable target must not fall back to Homebrew."
            );
            let libs = libs
                .to_str()
                .expect("Use a UTF-8 native library directory.");
            assert!(
                !libs.contains(['\r', '\n']),
                "Invalid link-library directory."
            );
            println!("cargo:rustc-cfg=fio_macos_portable");
            println!("cargo:rustc-link-search=native={libs}");
            println!("cargo:rustc-env=FIO_MAC_RUNTIME_KIND=portable");
        }
        Err(env::VarError::NotPresent) => {
            // A local development build deliberately uses this supported
            // package manager, never paths from user media or the shell.
            // ATK (screen-reader names) ships in Homebrew's at-spi2-core.
            for package in ["gtk+3", "cairo", "glib", "at-spi2-core"] {
                println!("cargo:rustc-link-search=native={prefix}/opt/{package}/lib");
            }
            println!("cargo:rustc-env=FIO_MAC_BREW={prefix}");
            println!("cargo:rustc-env=FIO_MAC_RUNTIME_KIND=development");
        }
        _ => panic!("FIO_MAC_PORTABLE must be unset or 1."),
    }
    // Use the same vector geometry as Windows, rasterized at the requested
    // pixel sizes (including Retina). Packaging adds PNG/ICNS containers.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for size in [16, 32, 64, 128, 256, 512, 1024] {
        let pixels = crate::art::mark(size, None);
        let mut rgba = Vec::with_capacity((size * size * 4) as usize);
        for p in pixels.pixels() {
            let p = p.demultiply();
            rgba.extend([p.red(), p.green(), p.blue(), p.alpha()]);
        }
        fs::write(out.join(format!("mac-{size}.rgba")), rgba).unwrap();
    }
}

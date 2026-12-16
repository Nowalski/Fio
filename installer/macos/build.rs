//! Native build inputs for Fio's macOS development bundle. No downloads,
//! package-manager calls, or code signing occur during a Cargo build.
use std::{env, fs, path::PathBuf};

pub fn configure([major, minor, patch]: [u16; 3]) {
    println!("cargo:rustc-env=FIO_MAC_BUNDLE_BUILD={major}.{minor}.{patch}");
    let prefix = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "/opt/homebrew",
        Ok("x86_64") => "/usr/local",
        _ => panic!("Fio macOS requires an arm64 or x86_64 target."),
    };
    // Absolute opt paths deliberately refer to the supported local package
    // manager, never the working directory, the user's media or a shell path.
    for package in ["gtk+3", "cairo", "glib"] {
        println!("cargo:rustc-link-search=native={prefix}/opt/{package}/lib");
    }
    println!("cargo:rustc-env=FIO_MAC_BREW={prefix}");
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

use std::{env, fs, path::PathBuf};
#[path = "src/art.rs"]
mod art;
#[path = "installer/macos/build.rs"]
mod macos;
#[path = "src/release_version.rs"]
mod release_version;

fn icon() -> Vec<u8> {
    const SIZES: [u32; 11] = [16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256];
    let mut directory = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut bits = Vec::new();
    for side in SIZES {
        let pixels = art::mark(side, None);
        let mask = side.div_ceil(32) * 4 * side;
        let bytes = 40 + side * side * 4 + mask;
        // ICO: dimension byte 0 means 256, followed by a bottom-up BGRA DIB.
        directory.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        directory.extend(bytes.to_le_bytes());
        directory.extend((6 + 16 * SIZES.len() as u32 + bits.len() as u32).to_le_bytes());
        for v in [
            40,
            side,
            2 * side,
            0x00200001,
            0,
            side * side * 4,
            0,
            0,
            0,
            0,
        ] {
            bits.extend(v.to_le_bytes());
        }
        for row in pixels.pixels().chunks_exact(side as usize).rev() {
            for pixel in row {
                let p = pixel.demultiply();
                bits.extend([p.blue(), p.green(), p.red(), p.alpha()]);
            }
        }
        bits.resize(bits.len() + mask as usize, 0);
    }
    directory.extend(bits);
    directory
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/art.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=src/release_version.rs");
    println!("cargo:rerun-if-env-changed=FIO_NIGHTLY_BUILD");
    let base = env::var("CARGO_PKG_VERSION").expect("Cargo package version");
    let version = env::var("FIO_NIGHTLY_BUILD")
        .map(|serial| format!("{base}-nightly.{serial}"))
        .unwrap_or(base);
    let parsed = release_version::ReleaseVersion::parse(&version)
        .expect("Fio build version: use stable x.y.z or FIO_NIGHTLY_BUILD=1..255");
    println!("cargo:rustc-env=FIO_BUILD_VERSION={version}");
    println!("cargo:rerun-if-changed=installer/macos/build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        macos::configure(parsed.numeric());
    }
    if std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() != Some("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let icon_path = out.join("fio.ico");
    fs::write(&icon_path, icon()).unwrap();
    // Common Controls 6 and long paths; the linker must not add its own.
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("installer/windows/FioPlayer.manifest");
    println!("cargo:rerun-if-changed=installer/windows/FioPlayer.manifest");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
    }
    let rc = out.join("fio.rc");
    let [major, minor, patch] = parsed.numeric();
    let resource_version = format!("{major},{minor},{patch},0");
    fs::write(
        &rc,
        format!(
            r#"1 ICON "{}"
1 24 "{}"
1 VERSIONINFO
FILEVERSION {resource_version}
PRODUCTVERSION {resource_version}
FILEOS 0x40004
FILETYPE 1
BEGIN
BLOCK "StringFileInfo"
BEGIN
BLOCK "040904b0"
BEGIN
VALUE "FileDescription", "Fio Player\0"
VALUE "FileVersion", "{version}\0"
VALUE "ProductVersion", "{version}\0"
VALUE "OriginalFilename", "FioPlayer.exe\0"
VALUE "ProductName", "Fio Player\0"
END
END
BLOCK "VarFileInfo"
BEGIN
VALUE "Translation", 0x0409, 1200
END
END"#,
            icon_path.display().to_string().replace('\\', "/"),
            manifest.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}

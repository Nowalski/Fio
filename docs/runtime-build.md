# Windows runtime and corresponding source

The downloadable Windows release bundles a Fio-built libmpv 0.42.0 and a lean set of its dependencies. The old developer preview runtime is not distributed. The Windows payload does not include the standalone mpv or FFmpeg executables.

## Contents of the corresponding-source release asset

- The exact versioned Fio source plus its Cargo.lock and full vendored crate sources, with an offline Cargo registry configuration.
- Original hash-pinned archives for every component of the runtime, including shader compiler subdependencies, the Khronos build headers, the exact Debian GCC/MinGW source packages, and the detached upstream signature for FFmpeg.
- The cross-toolchain Dockerfile, source-lock and build scripts, package inventory, dependency/component configuration, release package script, compiler versions/flags and license texts. This is not a claim of byte-identical builds on arbitrary toolchains.

## Build the Windows runtime

From this source tree, use Docker Desktop in Linux container mode with PowerShell 7+, and Python 3.11+. If starting from the corresponding-source release asset, the `runtime-source-cache` directory already has the archives: copy its contents into `artifacts/runtime-win64/.downloads` first. In a normal clone, use the lock’s official source archives:

```powershell
python .\runtime\win64\download.py
docker build -t fio-win64-toolchain:e1 .\runtime\win64
$recipe = (Resolve-Path .\runtime\win64).Path
$cache = (Resolve-Path .\artifacts\runtime-win64).Path
docker run --rm --network none --mount 'type=volume,source=fio-win64-rebuild,dst=/work' --mount "type=bind,src=$recipe,dst=/recipe,readonly" --mount "type=bind,src=$cache,dst=/delivery" fio-win64-toolchain:e1 bash /recipe/build.sh
docker run --rm --network none --mount 'type=volume,source=fio-win64-rebuild,dst=/work,readonly' --mount "type=bind,src=$recipe,dst=/recipe,readonly" --mount "type=bind,src=$cache,dst=/delivery" fio-win64-toolchain:e1 python3 /recipe/collect.py
```

The toolchain setup uses Debian's signed package repositories; exact release versions are listed in the build record. The playback compile above runs without a network and only uses the sources named in the lock. Use a clean build slot when the lock changes, and move any previous runtime output out of the way before collecting the new DLLs.

For local packaging, put the archive's dependency inputs into the runtime work directory: copy `compiler-source-packages` as `compiler-sources`, `compiler-package-notices` as `compiler-notices`, and `app/vendor` as `cargo-vendor`. When starting from a normal clone rather than the release source archive, use `runtime/win64/fetch-compiler-source.sh` inside a disposable toolchain container and `cargo vendor --locked artifacts/runtime-win64/cargo-vendor` to obtain those inputs. Then generate the notices and build the ZIP and MSI:

~~~powershell
python .\runtime\win64\make-notices.py $cache
.\tools\build-windows-release.ps1 -RuntimeRoot $cache -Offline
~~~

Building the Windows EXE needs the MSVC Rust toolchain and Windows SDK. Install WiX 5.0.2 and cache the matching UI extension before offline installer packaging. The corresponding-source archive includes an offline Cargo configuration; a normal clone must configure Cargo to use its vendored sources or have the locked crates cached already. Installer artwork generation needs Pillow from the build environment. For runtime attribution and offline notices, see [THIRD_PARTY.md](../THIRD_PARTY.md) and the release asset.

## Runtime scope

This build enables native Direct3D 11 and WASAPI, DirectWrite subtitles, dav1d 1.5.5, zlib and Schannel for direct HTTPS. FFmpeg is built with GPL version 3 enabled, `--disable-nonfree` and `--disable-libzvbi`. It does not add optical disc navigation or arbitrary web sites, and no nonfree codec pack or third-party DLL fetch happens in the application.

JPEG XL still-image decoding adds a pinned libjxl 0.13.0 plus its exact Brotli,
Highway and skcms upstream revisions. The offline build refuses network
provisioning and keeps the rest of the Windows runtime flags, notably
`--disable-nonfree` and `--disable-libzvbi`. The full-file animation demuxer
and FFmpeg's JPEG XL encoders are disabled deliberately. Check the exact
runtime receipt and corresponding source asset rather than inferring
support from accepted file extensions. The collector writes the sanitized
effective Windows CMake profile and compiler identity to
`config/jpegxl-config.json`, and binds its SHA-256 to the linked-runtime
receipt. Both package builders reject missing or changed records when the
JPEG XL decoder is enabled. Repair an older staged runtime by collecting
again from its exact offline build volume into a fresh staging directory.
The corresponding-source archive carries this record, not CMake's
path-bearing internal cache.

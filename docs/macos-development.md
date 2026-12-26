# Fio on macOS

## Apple Silicon preview

The [latest release](https://github.com/Nowalski/Fio/releases/latest) offers a standalone ZIP for Apple Silicon Macs running macOS 15 or later. The app is ad-hoc signed and lacks Apple notarization. Read the bundled *Read me first.txt* and compare the ZIP with the release checksums. The [Linux guide](linux.md#everyday-playback) covers the shared GTK player controls. Linux package and system integration instructions apply only to Linux.

The [0.1.19 build](https://github.com/Nowalski/Fio/actions/runs/51675758340) exercised both Stable and Nightly with synthetic clips and Homebrew hidden. CI checked changing pixels, selected audio and subtitle tracks, chapter counts and known decoded frame IDs. The tests used muted playback. Physical speaker output and display quality still require hardware checks.

## How the app is bundled

The source collector normally asks Homebrew for each formula’s matching
sources. For the exact Fontconfig 2.18.4 recipe whose upstream archive
changed compression, the collector can recover the original gzip from
[Fio 0.1.18](https://github.com/Nowalski/Fio/releases/tag/v0.1.18). It checks
the installed recipe, the entire previous source ZIP and the original
Homebrew archive digest before copying that single source file. See
[source.py](../installer/macos/source.py) for the pinned values.

Releases attach a **standalone** Apple Silicon app
(`Fio-VERSION-macOS-arm64.zip`) built by `installer/macos/standalone.py`:
Homebrew's GTK, libmpv, FFmpeg and their dependencies are copied into
`Contents/Frameworks` and rewritten to load from there, GTK's icons, schemas,
GdkPixbuf loaders and fontconfig setup go in `Contents/Resources`, and
`src/macos.rs` points the libraries at them at startup. CI plays it with
`/opt/homebrew` hidden (`standalone_check.py`), and `source.py` zips the
recipe and source archives of every bundled formula as
`Fio-VERSION-macOS-arm64-Runtime-Source.zip`. It is ad-hoc signed only (no
Developer ID, not notarized). The Homebrew-linked bundle below remains the
developer build. The Windows binary, Linux package
and Mac development bundle use the same Cargo package, lockfile and version.
The GTK desktop shell (historically named `src/linux.rs`), its player controls
and media rules are shared with Linux. Quartz supplies a native GL context,
with the same Cairo software fallback. The Mac adapter loads the native
Homebrew copy of libmpv by an absolute path, not a library from the current
media directory. No XQuartz or second Rust application is required.

## Local build and smoke test

Use a logged-in Mac desktop, Xcode command-line tools, Rust 1.91 or newer,
Python 3.9+, Homebrew and a shell running the native architecture. The primary
target is Apple Silicon in the standard Homebrew prefix. The x86_64 code path
expects its own native dependencies in /usr/local; it is not a promise of Intel
runtime support or current prebuilt bottles. This does not produce a universal binary.

From the repository root on a developer Mac:

```sh
brew install --formula gtk+3 adwaita-icon-theme mpv ffmpeg
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
python3 -m unittest discover -s installer/macos -v
mkdir -p artifacts/fixtures
python3 tools/desktop-fixture.py "$PWD/artifacts/fixtures/cfr-b.mp4"
python3 installer/macos/bundle.py
```

Use a new path for an existing fixture and pass that path to the bundler with
`--fixture`. An existing output is not overwritten. The first Cargo build may
download the locked Rust dependencies. The `FIO_NIGHTLY_BUILD` input follows the
same Rust parser as Windows. Stable and nightly get distinct bundle identifiers.

The bundle step uses Cargo's executable, generated Retina icon rasters and
version metadata. It checks library linkage and native architecture, then
runs the exact staged executable:

- `--version` must match the selected Cargo build.
- `--probe` must decode and render optical markers 76 and 77 at 3.040 and
  3.080 seconds with the software renderer. This is an **offscreen** check.
- `--private --smoke` and forced `--software` must advance a window's draw
  counter with a generated local clip, active audio and subtitle tracks,
  and two chapters. Each must also find colored pixels in the synthetic
  pattern, not just redraw white subtitles on black. This smoke-only
  readback checks the render target, not a screenshot of the display.
  The default renderer can fall back; inspect `render` in
  the receipt before making a GPU claim. The test is deliberately muted.

Successful runs leave a developer .app, its library inventory and a JSON
receipt in `artifacts/Fio-<version>-macOS-<arch>-development/`. The app still
needs the local Homebrew libraries and is **not** a portable package.

## What remains before a download

The optional, owner-dispatched Mac smoke workflow runs the same tests on a
native Apple Silicon runner and reports synthetic evidence in its job summary.
It neither signs nor uploads the app and cannot publish a release. A cross-target
Rust check alone does not test the dynamic loader, graphics or audio.

Test a clean Mac with a native GUI: open from Finder, use File Open and drag/drop,
confirm visible video and subtitles at 1x and Retina scale, audible sync, seek,
caption and chapter controls, queue changes, bookmarks, privacy, fullscreen and
Command-Q. Test hardware decode and external displays separately. Complete the
runtime redistribution, source and notice checks, provide a self-contained package
or a declared package-manager distribution, verify signing and notarization for
the intended channel, then retest the actual download. Do not imply parity with
the Windows installer updater, which has no Mac counterpart.

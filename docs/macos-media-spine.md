# Native Apple Silicon media spine

This is the **executable first native build stage**, not the macOS app
packager. It builds only the verified public playback inputs into a fresh
prefix. No uploads, installs into Homebrew, install-name edits, credentials,
signing, notarization or release steps are included.

## Local/approved diagnostic

Use an Apple Silicon Mac with a reviewed Apple Xcode/SDK selection, Python
3.12+, Meson, Ninja and pkgconf. Record exact tool versions. Rust is used
in the later Fio build after this media prefix and the approved GTK prefix
are ready. On the previously approved source-only Mac branch this stage
may emit synthetic logs and the concise receipt; it must not publish any
output archives or upload the native binary.

```sh
# A fresh scratch root; these commands never change /opt/homebrew or /usr/local.
cd /path/to/Fio
python3 runtime/macos/build_media_spine.py plan
python3 runtime/macos/build_media_spine.py fetch --archives "$RUNNER_TEMP/fio-archives"
python3 runtime/macos/build_media_spine.py verify --archives "$RUNNER_TEMP/fio-archives"
python3 runtime/macos/build_media_spine.py build \
  --archives "$RUNNER_TEMP/fio-archives" \
  --work "$RUNNER_TEMP/fio-media-first" \
  --xcode-build "$REVIEWED_XCODE_BUILD" --jobs 4
```

Set `REVIEWED_XCODE_BUILD` to the expected build number from the approved
runner SDK configuration, not any guessed default. The script verifies the
active Xcode identity. To advance in smaller phases, run first with
`--through dav1d`, then start a **fresh** work folder for `--through ffmpeg`,
and finally a fresh folder through `mpv`. The default builds all eight.
These phase gates repeat prior pieces to avoid interpreting a mutant
prefix or a partial build as a full success. They do not write into
already existing output folders.

The source preflight and cloud tests run on non-Mac hosts, but `build`
rejects anything other than native arm64 macOS. It checks source SHA-256,
upstream license-file presence, recognized runtime option declarations,
source tar paths and the exact versioned build order. Runtime compilation
uses the explicit system SDK, a fresh HOME/TMPDIR, a private pkg-config
prefix, and no download stage or Meson wrap downloads. Execute the build
stage with runner network isolated if a hermetic network attestation is
required; the script itself does not reconfigure the host network.

The build records options and output library digests/owners in
`media-spine-receipt.json`. It fails on unexpected dynamic dependency
locations, older components overwritten by later builds, non-arm64/native
dylibs, too-new deployment floors, or incompatible FFmpeg configure
results. It does not validate native video pixels, or represent licensed
distribution clearance. Treat any build probe failure as actionable
evidence; do not silently switch to installed Homebrew libraries.

## Next stage gate

Build the pinned Quartz GTK/Gdk/Cairo/GLib/Pango stack separately, with
the same native SDK floor and deliberate icon/resource selection. Review
matching source/licensing and both sets of native dependency manifests.
Integrate into a fresh shared prefix staging area with an **explicit**
ownership map and no collisions. Install the Fio portable binary using
that known native-libs prefix, collect GTK/GLib resource files as actually
requested, and copy dylibs under their reviewed runtime/install-ID
basenames (e.g. a staged regular `libmpv.2.dylib`, not a broken SDK
symlink). Re-plan relocation from the complete app before touching the
staged copies. A loader-relative static audit is followed by the native
moving-pixel/audio/caption tests and ordinary clean Finder launch.
Developer ID, notarization and Gatekeeper are subsequent owner-controlled
steps, not a substitute for a reproducible closed runtime. See
[the broader native runtime plan](macos-native-runtime-plan.md) and
[the final Mac release gate](macos-distribution-gate.md).

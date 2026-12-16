# First standalone Fio runtime: Apple Silicon source plan

**Not a standalone build or downloadable file.** This profile has verified
source archive bytes and option declarations, plus a tested static Mach-O
relocation planner. It has not compiled the GTK/media dependencies or Fio on
macOS, staged an actual candidate, or passed Finder/Gatekeeper.

## Shortest route

Keep Fio's existing Rust/UI and version. Use one thin arm64 Sequoia profile
(15.0 proposed floor) and software video first, with CoreAudio output and
CoreText fallback fonts. It is safer than copying the live Homebrew Cellar,
rebuilding the whole Homebrew graph, shipping an external dependency
bootstrapper, introducing a second UI, or waiting for an unverified GPU path.

The existing [native developer smoke](
https://github.com/Nowalski/Fio/actions/runs/49893534339/job/153760607191)
showed moving colored picture, chapters and selected CoreAudio and
subtitle tracks in software. OpenGL loaded the file but drew zero frames.
The candidate compiler options below are upstream-confirmed but cannot
inherit that runtime proof.

## Pinned inputs available now

`runtime/macos/source-profile-arm64.json` has 26 candidate components with
exact versions/URLs/SHA-256 values. Twenty-four files and 106 option names
were checked against the exact upstream archives. The core mpv and FFmpeg
pins intentionally match Fio's reviewed Windows source lock, not the binaries.
The remaining two (fontconfig and librsvg) are explicitly conditional and
were not downloaded for this profile. A role of `profile-choice` means
measure which source is really required, not that a file is already linked.
This list represents source input candidates; derive a final license,
linked/shared/static and resource manifest from actual native outputs.
Reference sources and digest provenance are in the manifest.

```sh
# Archives are already fetched under their pinned filenames. No installer
# downloads or network calls happen in these two checks.
python3 runtime/macos/verify_source_profile.py \
  runtime/macos/source-profile-arm64.json /isolated/source-archives
python3 -m unittest discover -s runtime/macos -v
```

Do not import toolchain binaries, package-manager bottle archives,
build-machine caches, secrets, or a player's media into corresponding source.
Keep upstream exact source/patches/licenses and a sanitized record of the
native compiler/SDK, effective build inputs and Fio revision. Finalize exact
closure only from the built artifact. Official Homebrew source checksums
are useful pins to independently hash downloaded upstream files; an
installed Homebrew bottle dependency/feed is not the shipping plan.

## Stage A: isolated native build

Use a separately authorized Apple Silicon Mac build environment. Pin the
verified Xcode/SDK selection by version and build number when the native lane
is created, set arm64 and the chosen deployment limit consistently. Verify
path provenance as well as CPU/SDK. Pin the chosen host Meson, Ninja,
pkgconf, Python and Rust versions. Generate a fresh private prefix and a
fresh build tree. Run builds offline once sources/tools are staged. Limit
`PKG_CONFIG_LIBDIR` to the isolated prefix, unset inherited package-search/
loader paths, disable Meson subproject provisioning (e.g.
`--wrap-mode=nodownload`), and fail on any unpinned dependency rather than
silently searching the host. Record effective configure results rather than
only the intended flag strings. Prefer shared libraries with reserved
Mach-O header space for relocation.

- **Base:** build PCRE2, libpng, Pixman, FriBidi, FreeType, HarfBuzz and
  Epoxy from the lock. Use the system SDK's Zlib and iconv where validated.
  GLib may need libffi/gettext according to the target and choices; use
  the staged pins if an audited build actually requires them. GTK's
  initializer will not work without a valid GDK backend and Cairo
  graphics/font support.
- **Media:** build dav1d, then FFmpeg 9.1 shared with explicit
  `--disable-autodetect` and `--enable-securetransport`, no
  libzvbi/nonfree or CLI binaries. Preserve bundled native decoders and
  avoid promising the broader Windows codec variants. Configure libass
  with CoreText, and build libplacebo without graphics backends. mpv
  requires libplacebo even for software rendering; do not drop it.
  Next build libmpv alone, keep CoreAudio + the AppKit/Cocoa C backend,
  omit Swift, Vulkan, native GPU output and optional script backends.
  [mpv's pinned software sources and deps](
  https://github.com/mpv-player/mpv/blob/v0.42.0/meson.build), [FFmpeg TLS
  configure checks](https://github.com/FFmpeg/FFmpeg/blob/n9.1/configure).
  Fail if SSL/GPL profile requested but the effective FFmpeg configuration
  did not produce those features. Verify native TLS trust (valid HTTPS
  succeeds and invalid certificate fails) rather than inferring it from
  configure. Software OpenGL experimentation should remain confined to
  development, not advertised by this portable build.
- **GUI:** build the GNOME stack Quartz-only: GLib, Cairo Quartz/Pixman,
  Pango CoreText, GdkPixbuf with built-in PNG, ATK and GTK without
  X11/Wayland. Epoxy is still a GTK dependency even if Fio chooses
  software video. ATK is necessary; the at-spi2-core lean `atk_only`
  option is described upstream as unsupported, so do not hardcode it
  as a production guarantee. First review native ATK/AppKit accessibility
  and obtain a verified recipe, then decide exactly what can be omitted.
  Fonts may use system CoreText rather than copying user's fonts/cache.
  Have an explicit resource strategy for compiled GSettings schemas,
  icon themes and loadable modules. Toolkit defaults can work on a
  build Mac yet fail in a moved bundle. No Homebrew lookup at runtime.
- **Icons (smallest option):** the Fio transport widget code for this ref
  references 18 named symbolic icons, and each source SVG was found
  exactly once in Adwaita 51.0. Bundle a curated set of PNG symbol
  variants or project-owned equivalents. Test paused/play, muted/boosted,
  fullscreen/restore and menus at 1x/2x plus native Open panels. Do not
  treat checkout placeholders as icons. If the GTK UI still needs
  SVG support after this, ensure a pinned, relocated librsvg/pixbuf
  module and attribution; don't inherit a loader cache from Homebrew.
  Keep the matching source SVGs/license text if distributing or
  converting Adwaita assets. Confirm actual icon tinting and the
  availability of required GTK internal glyphs without librsvg.

## Stage B: stage and prove an unshipped app

Build portable Fio with `FIO_MAC_PORTABLE=1`, the exact native library
directory and the same Cargo version as Windows and Linux. Stage only
approved compiled libraries/resources. Place the app executable and
portable runtime receipt at the locations defined in the loader feature.
The runtime receipt is a fixed profile marker, not authority to load any
path and not a code signature.

Put the native app/libs in a fresh private staging directory, with their
existing install IDs. Retain records outside the bundle.

```sh
python3 runtime/macos/relocation_plan.py /private/stage/Fio.app \
  --isolated-prefix /private/fio-prefix > /private/stage/relocation-plan.json
```

List every intentional non-imported GTK native module by its staged
bundle-relative path with `--module`. libmpv is a mandatory explicit root.
This produces relink *instructions*, including exact before hashes and
ambiguous/unresolved-closure rejection. It does not modify code.
Review the result, then apply literal `install_name_tool` edits only to
disposable stage copies after verifying their before digests. Preserve
system references, do not make global changes or use DYLD overrides to
mask a missing path. Re-run the existing `audit_distribution.py` against
the actual resulting folder and locked inputs. Validate native late loads
and bundle-relative resource access, plus runtime build dependencies
and source closure (including static inputs and material used to build
PNG/docs). A white window or visible captions with black video does not
satisfy the test.

On a clean OS account without Homebrew, move the candidate to a new path,
launch normally, and run the RGB marker tests in software. Test actual
audible audio/video sync, SRT and ASS captions, chapters, bookmarks on
the app's selected file, still images, HTTPS, True/False Private, Finder
Open, drag/drop and fullscreen. Record exact executable and artifact
hashes. Do not claim macOS 15 minimum until the clean-machine pass actually
tests that floor, nor claim Intel from an arm64 build. After this, actual
distribution signing, notarization, normal quarantined Finder launch and
exact public-package/source approval remain separate gates described in
[macOS distribution gate](macos-distribution-gate.md).

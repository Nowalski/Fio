# Apple Silicon Quartz source build diagnostic

This is an executable native dependency build and test recipe, **not an
installer, distribution manifest, or macOS support claim**. The recipe
was preflighted against 18 verified official archives, two exact upstream focus patches, and 134
declared switches; the exact build and the C probes still need a native run.

## Run in a pinned macOS environment

Use the reviewed Apple Silicon runner and Xcode build number. Provision
Ninja, Meson, pkgconf, and Python 3.12+ as build tools beforehand. The
driver never installs system packages, signs, starts a service, or
publishes. Use a fresh per-run work directory and, if required, enforce
network denial after the fetch step at the runner level.

```sh
python3 runtime/macos/build_quartz_stack.py plan
python3 runtime/macos/build_quartz_stack.py fetch --archives "$RUNNER_TEMP/fio-quartz-src"
python3 runtime/macos/build_quartz_stack.py verify --archives "$RUNNER_TEMP/fio-quartz-src"
python3 runtime/macos/build_quartz_stack.py build \
  --archives "$RUNNER_TEMP/fio-quartz-src" \
  --work "$RUNNER_TEMP/fio-quartz" --xcode-build "$FIO_XCODE_BUILD" --jobs 4
```

The default build ends at Epoxy. It first builds the locked libffi, PCRE2
(without its optional JIT), libpng, Pixman, GLib, FreeType, FriBidi,
HarfBuzz, Cairo, Pango, and GdkPixbuf sources. The first native cut can
instead use `--through glib`. The normal Quartz build checks actual native
Cairo Quartz+font support and Pango CoreText, audits thin dylib imports
against the isolated prefix/system libraries, and renders synthetic text
to a red Quartz surface. It verifies both the red background pixels and
the actual rendered text pixels after writing and reloading a PNG without
an external GdkPixbuf loader cache. Archive verification, generated
headers, successful linking, and this pixel check are separate evidence.

Use a separate fresh work directory and `--through gtk+3` for the
additional Quartz GTK diagnostic. It builds pinned libxml2, the D-Bus
client library, the supported full AT-SPI build (not the upstream
unsupported ATK-only switch), desktop schemas, and Quartz-only GTK.
It leaves the full build inventory in the isolated prefix; it does not
install or ship D-Bus or AT-SPI services. If this diagnostic step runs
successfully with an available windowing session, its C probe requires a
Quartz display, the native compiled GTK and GNOME schemas, and an
accessible GTK button name. The name is internal GTK/ATK evidence, not
an Apple VoiceOver test.

## What these sources actually require

- GLib 2.90.2 imports GVDB from its own tarball and always expects an
  intl implementation, even when its translation targets are off. The
  exact upstream wrap hashes proxy-libintl 0.5. The driver checks that
  wrap, stages its separately verified archive into Meson's offline
  cache, and insists on its library in the result. This proxy is
  stub-only, not a way to ship GTK/GLib translations. If first-run UI
  language coverage requires upstream translations, build and audit
  real gettext 1.0 rather than implying the proxy translates. Keep
  exact statically compiled GVDB and dynamically compiled intl sources.
- Quartz GTK requires ATK, Epoxy, Cairo Quartz plus Cairo GObject, and
  PangoCairo. X11 and Wayland are not prerequisites for a Quartz build.
  But in AT-SPI 2.62.2, `x11=disabled` and `dbus_glib=disabled` do not
  remove the required `dbus-1` library in full mode. Both full and
  unsupported `atk_only=true` configure paths still require libxml2.
  D-Bus 1.16.6's exact `message_bus=false` branch omits Expat/daemon
  while still building client code. The diagnostic also disables
  launchd and systemd integration. The source and checksum files are
  available from [D-Bus upstream](https://dbus.freedesktop.org/releases/dbus/)
  and [GNOME libxml2 releases](https://download.gnome.org/sources/libxml2/2.15/).
- Unpatched GTK 3.24.52 has native focus regressions. Both upstream
  backports, [dialog open](https://github.com/GNOME/gtk/commit/f80b61d6c8d6de0ce80c29052590c359a7f4b465)
  and [parent focus on dialog close](https://github.com/GNOME/gtk/commit/9667dc9166513ba0e99043920cf80562f8a8b926),
  are staged from exact checksum pins. Preserve them in corresponding
  source and confirm keyboard focus on Open/Cancel/Escape in the moved
  app. The first compile should report SDK/compiler errors rather than
  inheriting a broad compiler warning suppression from a package recipe.
- GTK 3.24.52 registers the AT-SPI bridge under `GDK_WINDOWING_X11`.
  Adding libatk does not fill the macOS accessibility tree. GNOME
  [introduced native macOS accessibility in GTK 4.18 with AccessKit](https://blogs.gnome.org/gtk/2025/).
  Before a macOS accessibility claim, implement an AppKit/AccessKit
  adapter for Fio's controls or move its Mac UI to that supported
  backend, then verify VoiceOver/Accessibility Inspector names,
  roles, states, value adjustment, keyboard focus, and modal return.
  Keep keyboard and native file picker in standard acceptance
  whether or not that work ships in the same release.
- GTK's print configuration is file-only and input modules are built
  into GTK for this diagnostic. GdkPixbuf is PNG-only. The purpose is a
  smallest auditable dependency stack, not claiming all GTK
  functionality. Source-built media support does not inherit GTK's
  thumbnail format matrix: prove Fio still images/open-dialog
  behavior after integration, with PNG/JPEG/ICC and 1x/2x icons used
  by the product. Include only audited, licensed icon/module assets.

## Fix these before the moved-bundle acceptance run

1. Use a **single shared final dependency prefix** or a reviewed
   dependency graph stitching plan. The media and Quartz diagnostic
   prefixes both intentionally build FreeType/FriBidi/HarfBuzz. Do not
   overlay those trees or accept two distinct dylibs with equal
   install-name basenames. Record build/config/source ownership from the
   actual final library. Don't ship AT-SPI daemons just because the
   build prefix contains them: start from Fio's Mach-O loads plus
   explicit runtime module roots and prove what is reached.
2. GTK's Quartz relocation uses **NSBundle resourcePath** and looks
   below `Contents/Resources/share`, `lib`, and `etc`; Ship schemas and
   icons at the paths actually queried (or explicitly initialize
   validated app-local roots) before GTK/GLib use. GSettings's default
   schema search isn't the same as GTK's relocation; point it at
   the canonical bundled schema cache or use a bundle-specific lookup.
   For GIO dynamic modules, GLib 2.90.2 looks for `gio/modules` beside
   the loaded dylib, and if missing falls back to the build prefix.
   Use an explicit audited late-load policy and make App/Build-only
   directories distinguishable. Built-in PNG avoids an arbitrary
   pixbuf module cache for this initial profile.
3. Build portable Fio against that same dependency prefix, stage
   listed resources/modules, and rewrite install names only on
   disposable copies. Run CPP/SDK gate, distribution auditor, then
   launch the moved bundle on an unsupplied clean Mac without any
   Homebrew or build-prefix access. Exercise real changing pixels,
   audio, subtitles, chapters, native Open, menu and keyboard flows,
   sleep/resume and quit, plus confirmed resource resolution. The
   diagnostics do not substitute for signed/notarized package testing
   with Gatekeeper intact, or for an exact corresponding-source
   manifest and platform release artifact.

# Fio macOS distribution gate

**Maintainer decision, 2026-12-19:** releases attach an *untested preview*
zip of the development bundle (`.github/workflows/macos-preview.yml`). It is
ad-hoc signed, not notarized, and contains only Fio's own executable, icon and
notices; it links the user's own Homebrew GTK and libmpv. The gate below still
applies to a **standalone** Mac download. Do not bundle Homebrew libraries into
the preview.

**Do not publish a standalone Mac download from the current development bundle.** The
[native Apple Silicon job](https://github.com/Nowalski/Fio/actions/runs/49893534339/job/153760607191)
at 6bcfc48 verified software-decoded pictures, CoreAudio and caption track
selection, chapters, and offscreen frame markers 76 and 77. It was muted.
OpenGL loaded and advanced but reported **zero draw callbacks**. None of that
tests standalone Finder launch, physical audio or the consumer download.

## First production target

Use one Cargo version, source, project and release tag across all platforms.
Initially build one thin Apple Silicon download for a verified macOS minimum
with software rendering as the default. Intel, OpenGL, hardware decode, HDR
and Windows Frame Lab parity remain outside that claim. A hosted Apple Silicon
runner does not prove compatibility with Intel or older macOS versions.
The current Homebrew developer build is not a standalone installer.

## Pin the runtime and the matching source

1. Extend the separate runtime build process to use a **reviewed, staged macOS
   sysroot**, not the machine's installed Homebrew prefix. Start from the
   approved mpv and FFmpeg source releases and intentionally configured features.
   Pin exact source archive digests, revisions, submodules, patches, notices,
   compiler/SDK settings and generated inputs. Document what the build really
   links, including static libraries and generated sources. Build with no
   package or network fallback. Review license compatibility and advertise
   only the codec support of the actual build. Do not redistribute proprietary
   system frameworks.
2. Include the GTK/GDK, GLib/GObject/GIO, Cairo, Pango, GdkPixbuf, text/shaping,
   font/locale, icon and TLS assets needed by that build. **Use build records
   and a native trace**, not just this list. Explicitly review all runtime
   modules, e.g. Pixbuf SVG, GIO and input methods, plus schemas, fonts, and
   configs. Prefer a small built-in or explicitly bundled image loader set,
   and system fonts rather than redistributing a font package. Verify that
   icons display and direct HTTPS streams validate certificates without
   requiring Homebrew or disabling TLS verification.
3. Homebrew receipts/formulae/attestations are useful provenance for the
   development run. They are not the complete corresponding **source** of a
   relocated distribution. Homebrew's [relocatable bottle](
   https://docs.brew.sh/Bottles#cellar-cellar) refers to its Cellar layout,
   not readiness for an arbitrary .app. The tested dev run installed GTK
   3.24.52_1, mpv 0.42.0_1, Adwaita 51.0 and FFmpeg 9.1. The inspected
   arm64 Sequoia mpv bottle has a minimum deployment target of 15.0, 19
   Homebrew-prefix imports and an Xcode toolchain Swift RPATH. Its
   [published bottle digest](https://formulae.brew.sh/api/formula/mpv.json)
   matched the bytes inspected. Avoid copying this machine-specific
   tree. Scope nonessential feature dependencies explicitly rather than
   bundling everything present in that recipe.
4. Map each delivered file to its exact build inputs and applicable licenses,
   including resource/theme assets and the Rust dependencies. Record image
   install-name graph, architecture, toolchain and OS target, source/recipe/
   patch/notice hashes and output hashes. Share a matching source archive with
   the actual build and packaging scripts alongside the downloadable binary.
   Don't reuse the Windows runtime manifest, and don't treat a manifest
   field alone as proof of legal compliance. See the [GPL version 3 text](
   https://www.gnu.org/software/gsl/doc/html/gpl.html), especially section 6.

## Relocate without relying on Homebrew

- Preserve `installer/macos/bundle.py` as a development tool. Add an explicit
  distribution build profile taking a verified local sysroot. It should not
  compile in `FIO_MAC_BREW` or fall back to it. Rust's late-loaded libmpv does
  not appear in the launch binary's normal imports. Resolve the application
  bundle's `Contents/Frameworks/libmpv.2.dylib`, not the working directory,
  PATH or a user-supplied library path. Reject anything that escapes the
  current bundle.
- Stage just the reviewed files: `Contents/MacOS/FioPlayer`,
  `Contents/Frameworks` for nested native code and `Contents/Resources`
  for data and notices. Never rewrite Homebrew's live files. Reserve Mach-O
  header space at build time if needed. Rewrite each non-system import in
  the **staged copies** to its audited `@loader_path` destination, with
  stable, distinct library IDs. Keep macOS system dylibs external and leave
  no search paths pointing outside the app. Revalidate the post-rewrite
  install names, architecture, compatible OS target and exact digest.
  [Apple's relocation guide](
  https://developer.apple.com/documentation/xcode/embedding-nonstandard-code-structures-in-a-bundle).
- Remove the current plist `LSEnvironment` Homebrew GSettings/XDG values in
  the distribution profile. Use bundle-path resource APIs (e.g. GTK's
  icon-theme search and explicit bundled GSettings schema). Loader/IM caches
  may have absolute paths: avoid a build-machine cache, and use a reviewed
  relocation-aware mechanism if one must be generated under per-user state.
  Never write into the signed app at runtime or rely on changing the
  working directory or an injected search path. See [GTK resources](
  https://gnome.pages.gitlab.gnome.org/gtk/gtk3/running.html) and
  [GdkPixbuf module initialization](
  https://gnome.pages.gitlab.gnome.org/gtk/gdk-pixbuf/type_func.Pixbuf.init_modules.html).
- Audit late loads and resource lookups separately from the static graph.
  Font, icon, TLS and optional library paths may not be visible in install
  names. Treat an embedded developer prefix in a bundled dylib as a
  review item, not proof either of an import or of independence. Re-hash
  after any relocation/signing operation that changes binary bytes.

## Offline staged app gate

Run the audit on macOS or a Linux POSIX filesystem. Windows cannot attest the native executable permission bits.

```sh
python3 installer/macos/audit_distribution.py \
  '/absolute/path/Fio.app' /absolute/path/mac-release-lock.json /absolute/path/source-inputs
python3 -m unittest discover -s installer/macos -p 'test_audit_distribution.py' -v
```

Top-level lock keys: `format` (1), `version` (Cargo SemVer), `arch`
(`arm64` or `x86_64`), `minimum_macos`, `sources`, `files`,
`dynamic_roots`. `sources` maps names to `version`, `license`, `upstream`,
`archives`, `recipe`, `patches` and `notices`. `archives` and `notices` are
nonempty arrays, `patches` may be empty, and `recipe` is one record. Each
record is a source-root-relative `path` and a lowercase `sha256`. `files`
maps every app-relative file's `sha256` to its reviewed `source` component.
`dynamic_roots` includes `Contents/Frameworks/libmpv.2.dylib` and the
approved GTK module entry paths. The signed app itself has a small
`Contents/Resources/runtime-receipt.json` with exactly four fields: `schema`
(`fio-macos-runtime-closure-v1`), `version`, `architecture` (`arm64` or
`x86_64`), and `libmpv` (the single known package-relative path above).
It is a build-profile marker, **not** a signature or configurable load
path. Keep signature/final hashes in the separately reviewed lock.
Don't regenerate the version-controlled
reviewed lock from the app about to be assessed just to make it pass.
Have a reviewed pre-signing inventory, then separately record the final
signature and resulting file hashes outside the app.

This intentionally narrow gate rejects fat binaries, shell launchers,
Homebrew, alias/symlink frameworks, and a second updater/helper executable.
It records load commands and source inventory, not arbitrary late behavior,
signing, source sufficiency or real playback. Success is `static-only`,
not `release-ready`.

## Native acceptance and distribution

1. Before signing, run native diagnostics from a fresh account **without
   Homebrew**. Verify late-load traces stay inside the bundle or documented
   system paths. Test a moved copy in a path with Unicode/spaces and a
   different CWD. Verify video and stills, HTTPS, embedded/external captions,
   subtitle size and placement, audible lip sync, queue, chapter and
   bookmark state, Private mode, File Open, drag/drop, fullscreen, and
   Command-Q. Check 1x and Retina and run a longer playback sample.
2. Have the owner select a **Developer ID Application** identity. Keep
   secrets out of the repo, app and CI logs. Sign reviewed nested code
   first and the app last with Hardened Runtime and secure timestamps.
   Keep Library Validation enabled and avoid debugging or runtime-relaxing
   entitlements. Check the exact artifact's nested signatures and app
   seal. No ad hoc substitute and no weakening Gatekeeper.
   [Apple signing guidance](
   https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac).
3. Prefer a signed drag-to-Applications DMG, not a privileged installer.
   Have notarization authorized independently, review the log, staple,
   and validate the ticket and Gatekeeper distribution result on the
   exact final bytes. See [Apple notarization](
   https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)
   and [distribution testing](
   https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution).
4. **Consumer gate:** on a different clean Mac or fresh snapshot at the
   advertised version floor, use a normal browser download of the exact
   candidate, leave quarantine/SIP enabled, mount it in Finder, and
   launch normally. Test after moving to Applications and again after
   relaunch. Record notary ID, signing team, final package SHA, exact
   build source and the gate receipt. Add the site download only after
   those exact binaries and matching source have passed every gate.

Format 2 adds a top-level `build_inputs` map from each owning component
to its recorded build inputs (for example, libplacebo to Jinja2 and
MarkupSafe). Inputs need not ship files, but every source record must be
reachable from a shipped file owner. The dedicated source payload directory
must contain exactly the referenced archives, notices, patches and recipes;
keep the lock and build logs outside it. Both formats require nonblank
shipped notices and validate GTK/Pixbuf loader configurations. These checks
do not establish license compliance, native playback, or signing.

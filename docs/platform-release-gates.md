# Shared Windows, Linux and macOS release gate

The repository has **one** app version in the root Cargo manifest. All packages read that version; architecture and OS belong in asset names, not parallel release counters. An audited commit and a single tag are the unit of release. Do not regenerate or replace assets under an already published tag. The Windows portable/installer build and corresponding-source build derive the version from locked Cargo metadata and reject a conflicting executable or requested archive version.

## What earns a download link

| Platform | Build and distribution gate | Installed playback gate |
|---|---|---|
| Windows x64 | Extracted ZIP and per-user MSI match the corresponding source and pinned runtime hashes. Verify updater policy, signature companion, upgrade and clean install in a disposable identity before a public release. | Local AVC/HEVC, subtitles and audio, direct HTTP(S), seek and inspect a real frame, close. Keep Frame Lab and ordinary shortcuts working. |
| Linux | Package for the exact tested distribution and CPU architecture. Validate the libmpv/GTK runtime floors and desktop registration. An installed apt dependency is distinct from a redistributed runtime. If bundled, provide complete matching source/notices. | Launch the actual installed package in an isolated GUI. Validate real presented video, a working audio path, captions, seek, resize, controls, close/reopen and display-session requirements. X11, XWayland and native Wayland are independent claims. |
| macOS | Build a real `.app` for each claimed CPU architecture, verify dependencies are resolved on a fresh macOS machine, collect matching runtime sources/notices when bundling, and verify Developer ID signing/notarization and Gatekeeper behavior before normal distribution. | Native macOS playback at the claimed minimum version and on each offered architecture. Exercise app launch from Finder, inputs/video resizing, seek, audible playback, captions, file picker and reopen/quit. Cross-compilation and a unit test alone do not count. |

Run the same hashed synthetic fixtures where possible. Report the OS/renderer/backend/architecture, exact binary SHA-256, visible frame/test result, and anything not covered. Build can happen on per-platform CI runners, but direct GUI/media evidence is separate from compilation. Never request bypassing Gatekeeper or Windows security to make a download seem easier.

Keep existing stable Windows links until the new approved packages are anonymously downloadable and hashes, source provenance, and release metadata match. On GitHub Pages, only show buttons for validated assets. State the OS/architecture and support limitations beside the link, keep the default Windows route intact, and test desktop/mobile/keyboard access. A missing operating system is labeled as not yet offered, not an empty download.

References: [GitHub Actions hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), [Apple's notarization requirements](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), [mpv loadfile command compatibility](https://mpv.io/manual/stable/#command-interface-loadfile).

## Verified developer checkpoints

- Windows: the exact 0.1.6 extracted marker-authoring preview exercised active scene buttons, per-video save, JSON round-trip, and private mode. It also includes fully repainted Win32 sliders and unstyled subtitle colors.
- Linux: Debian 13 amd64 preview from 955d1ef080 passed installed X11 and nested Wayland, changing video pixels, audio output to a private PulseAudio sink, captions, chapter and bookmark jumps, direct loopback HTTP, and package purge/reinstall. The combined source below still needs its own package receipt.
- macOS: Apple Silicon run https://github.com/Nowalski/Fio/actions/runs/49893534339 built a native development .app. Default and explicit software rendered changing colored pixels (876 saturated pixels, nine changed samples), selected CoreAudio and SRT, and read two chapters. Offscreen verification matched frame IDs 76/77 at 3.04/3.08s. The clip was muted; physical audio/display and hardware playback were not verified. The separate experimental OpenGL check drew zero frames. Finder launch, Intel playback, dependency closure, signing and notarization remain release gates.
- All platforms use Cargo 0.1.6. These are distinct preview builds, not an assertion that every platform has every feature or that a public coordinated download exists.

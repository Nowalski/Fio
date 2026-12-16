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

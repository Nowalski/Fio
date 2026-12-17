# Fio Round 7: Keep on top (Windows)

## Feature choice

[The VLC user documentation](https://docs.videolan.me/vlc-user/en/support/faq/vlcmediaplayer.html) describes a player-level “Always on top” control in its video menu. [The libmpv 0.42 manual](https://github.com/mpv-player/mpv/blob/v0.42.0/DOCS/man/options.rst) documents its own window mode, but Fio embeds libmpv inside a Win32 owner. Using mpv's window option would target the wrong layer and its documented fullscreen behavior differs. The relevant native contract is [Win32 SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos).

Two original reports made the design trade-off concrete: [MPC-HC #1488](https://github.com/clsid2/mpc-hc/issues/1488) describes trouble switching away from a pinned fullscreen player; [MPC-HC #3849](https://github.com/clsid2/mpc-hc/issues/3849) describes a hover preview appearing below its pinned player. They are user reports about another player, not tests of Fio. An offscreen Win32 check independently reproduced what happens if Fio suppresses owned-window ordering: the owner becomes topmost without its existing popup, and demotion can leave that popup pinned. The implementation deliberately retains native owned-window handling; the new Rust test exercises both directions.

Other candidates: speed and frame stepping already exist; a per-item stop-after-playing toggle would overlap with existing automatic-next controls and need repeat/shuffle policy; subtitle-line navigation is useful but requires validating multiple subtitle tracks and bitmap/unknown timing. A window pin fills a daily-use gap without new media or rendering behavior.

## Behavior and scope

Use **Keep on top** in a right-click menu or More. Shift+F10 opens the Windows context menu without a mouse. The choice is session-only, off in every new window, and works with compact audio. Fullscreen suspends the pin so other apps can appear above Fio; exiting restores it with the windowed placement. It does not place Fio above all other topmost or system surfaces. Owned Fio tools follow ordinary Win32 z-order rules. The change has no engine commands, polling, network calls, settings migration, new dependencies, third-party source, media or copied artwork. Playback is still supplied by the existing app-local runtime; no performance win is asserted.

Windows only. Linux/macOS are unchanged. Native tooltip/popup ordering and windowed/fullscreen geometry are more important here than use of a backend option flag. Scope and timeline use their existing owned windows; this round does not claim broad mixed-DPI, screen-reader, or third-party Always-on-top tool compatibility.

## Reproduction

The reviewer runs the native test with two exact local portable folders, a generated numbered animated video and the WGC observer built from the same workspace. E.g. `python -B bench/window_pin_windows.py --candidate <new FioPlayer.exe> --baseline <previous FioPlayer.exe> --video <synthetic AVC/HEVC clip> --token <marker token> --observer <measure_fio.exe> --output <private QA folder>`. The optional `--menu-capture <capture_fio.exe>` creates a menu-only PNG. The test creates a 10-second silent WAV, its own overlapping normal window, and private Fio windows. It sends only targeted window messages; it does not move the pointer, record the desktop, open personal files or alter installations.

Run `cargo fmt --all -- --check`, `cargo test --locked --offline --all-targets`, and `cargo clippy --locked --offline --all-targets -- -D warnings`. Existing Windows build prerequisites, including NASM, do not change.


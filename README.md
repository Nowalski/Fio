<div align="center">

<img src="site/favicon.svg" width="64" height="64" alt="Fio mark">

# Fio Player

**Watch closely.**

A native Windows media player with a Frame Lab for comparing cuts and finding the frame that matters.

[Website](https://nowalski.github.io/Fio/) · [Download Fio](#download-fio) · [Build on Windows](#build-on-windows) · [Report a bug](https://github.com/Nowalski/Fio/issues)

Windows 11 x64 · 0.1.5 · GPL-3.0-or-later

</div>

![Fio Frame Lab showing two versions of the same mountain lake side by side](site/assets/split.webp)

## Cinema and Frame Lab

- **Cinema:** Open local movies, music, stills and playlists. Use chapters, zoom the timeline, loop a range, or hover to preview a frame on supported local SDR video. Direct HTTP(S) media URLs are supported; HLS, DASH and DRM are not.
- **Frame Lab:** Play two cuts side by side or in a draggable wipe with one audio source. Pause, step, adjust an offset, and export timecoded notes or a frame. This isn’t a nonlinear editor.
- **Make it yours:** Search and reorder the queue, shuffle, resume local video, attach audio and subtitles, and use a second text subtitle track. Compact mode is designed for listening. Cinema grading and brightness affect supported SDR viewing, not source files.
- **Local by default:** No sign-in, ads, analytics or paid tier. Recents, resume positions and preferences stay on your computer. Use **FioPlayer.exe --private** to run without reading or saving those settings. Exports you explicitly request still create files.

## Download Fio

**Fio 0.1.5 for Windows 11 x64.** Use the per-user MSI for a normal install, or extract the whole portable ZIP to a new folder and run `FioPlayer.exe`. Both include Fio’s independently built playback runtime. No separate codec setup is needed. The installer adds a Start Menu entry and selects the optional Desktop shortcut by default; you can deselect it during setup.

[Windows installer](https://github.com/Nowalski/Fio/releases/download/v0.1.5/Fio-0.1.5-Setup-x64.msi) · [Portable ZIP](https://github.com/Nowalski/Fio/releases/download/v0.1.5/Fio-0.1.5-win64-Portable.zip) · [Checksums and corresponding source](https://github.com/Nowalski/Fio/releases/tag/v0.1.5)

The downloads are unsigned, so Windows may show a reputation warning. In an installed copy of Fio 0.1.5, **More → Check for updates** can download an independently authenticated release. **Install and close Fio** then opens the normal Windows Installer. Nothing runs automatically. Install 0.1.4 or later manually if you're on 0.1.3 or earlier. [How update verification works](docs/windows-updates.md). The full desktop app is tested on **Windows 11 x64**. Debian 13 x64 preview playback has been tested on X11 and Wayland; it does not include every Windows feature. No macOS download is offered yet.

## Build on Windows

You need 64-bit Windows, [Rust 1.90+ with the MSVC toolchain](https://www.rust-lang.org/tools/install), [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the Windows SDK, and PowerShell. Supply an x64 `libmpv-2.dll` with client API 2.6 or later from a trusted source, with its own notices and required companion libraries. Choose a build with the video/audio components you need; different runtimes can behave differently. Fio expects a self-contained runtime for the one-command layout below and cannot infer which companion binaries your distributor requires. See [third-party and distribution notes](THIRD_PARTY.md).

```powershell
git clone https://github.com/Nowalski/Fio.git
cd Fio
.\tools\build-from-source.ps1 -RuntimeDll "C:\Path\To\libmpv-2.dll"
.\dist\Fio-SourceBuild\FioPlayer.exe
```

Cargo downloads locked Rust build dependencies on the first build. The script does not fetch a playback DLL, install a system codec, change default apps, or publish a binary. Keep the media DLL and the supplied notices beside the executable. **F1** opens the shortcut guide.

| Action | Shortcut |
| --- | --- |
| Play / pause | Space |
| Fullscreen | F or F11 |
| Queue | Q |
| Frame Lab | L |
| Compare a second file | B |
| Step backward / forward | Comma / period |
| Leave a timecoded note | N |
| Preferences | Ctrl+, |

## Contribute

Start with [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md). [How Fio compares with VLC, MPC-HC and ffplay](bench/PEER_PLAYERS.md) has measured results and the tool to repeat them. Use owned or properly licensed fixtures, run the relevant checks, and include paired performance evidence for hot-path changes. Every PR needs a human maintainer review before merge.

Run `cargo fmt --all --check`, `cargo test --all-targets --locked` and `cargo clippy --all-targets --locked -- -D warnings` before opening a pull request. [Captions, networks, exports and more](QUICKSTART.md) · [Changelog](CHANGELOG.md) · [License](LICENSE)
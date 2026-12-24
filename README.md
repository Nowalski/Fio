<div align="center">

<img src="site/favicon.svg" width="72" height="72" alt="">

# Fio

**A local media player and frame review toolkit**

A free, open-source media player for Windows and Linux, with a preview for Apple Silicon Macs.<br>
Clean when you just want to watch. Frame-precise when you want to see what changed.

<a href="https://github.com/Nowalski/Fio/releases/latest"><img alt="Latest stable release" src="https://img.shields.io/github/v/release/Nowalski/Fio?label=stable&amp;color=168d78"></a>
<a href="https://github.com/Nowalski/Fio/releases/tag/nightly"><img alt="Latest nightly build" src="https://img.shields.io/github/v/release/Nowalski/Fio?include_prereleases&amp;filter=*nightly*&amp;display_name=release&amp;label=nightly&amp;color=6a5acd"></a>
<a href="https://github.com/Nowalski/Fio/releases"><img alt="Total GitHub release asset downloads" src="https://img.shields.io/github/downloads/Nowalski/Fio/total?label=asset%20downloads&amp;color=168d78"></a>
<a href="https://github.com/Nowalski/Fio/actions/workflows/pr-validation.yml"><img alt="CI: pull request checks" src="https://img.shields.io/badge/CI-pull%20request%20checks-168d78"></a>
<a href="LICENSE"><img alt="License: GPL 3.0 or later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-168d78"></a>

**[Download Fio](#download)** · [Website](https://nowalski.github.io/Fio/) · [Quick start](QUICKSTART.md) · [Benchmarks](bench/PEER_PLAYERS.md) · [Report a bug](https://github.com/Nowalski/Fio/issues)

<sub>Windows · Linux · macOS preview · No account, ads or analytics</sub>

<br>

<img src="site/assets/search-player.webp" width="860" alt="Fio on Windows paused on a mountain lake at sunset, showing the subtitle line “One more pass across the lake.”">

</div>

## Download

Choose a package below, or open the [latest stable release](https://github.com/Nowalski/Fio/releases/latest) for all assets. The download badge counts release asset requests, not unique users or installs.

| Platform | Get Fio 0.1.19 | Notes |
| --- | --- | --- |
| **Windows 11 x64** | [Installer (MSI)](https://github.com/Nowalski/Fio/releases/download/v0.1.19/Fio-0.1.19-Setup-x64.msi) · [Portable ZIP](https://github.com/Nowalski/Fio/releases/download/v0.1.19/Fio-0.1.19-win64-Portable.zip) | Full Windows feature set. Playback runtime included; no codec pack needed. |
| **Linux** | [Debian 13 amd64 (.deb)](https://github.com/Nowalski/Fio/releases/download/v0.1.19/fio-player_0.1.19_amd64.deb) | A native GTK app using your system libmpv, with Frame Lab, scopes, review notes and intro detection. The official package is tested on Debian 13 amd64; other distributions are not verified. It has the same viewing and review tools as Windows; updates are installed with apt. [Linux guide](docs/linux.md) |
| macOS (early) | Apple Silicon zip on the [latest release](https://github.com/Nowalski/Fio/releases/latest) | Self-contained and lightly tested. Needs macOS 15 or later. It is not notarized by Apple, so the first time open it once, then choose **Open Anyway** in System Settings › Privacy & Security (see *Read me first.txt*). [Mac notes](docs/macos-development.md) |

[Release notes](https://github.com/Nowalski/Fio/releases/tag/v0.1.19) · [Checksums](https://github.com/Nowalski/Fio/releases/download/v0.1.19/Fio-0.1.19-SHA256SUMS.txt) · [Corresponding source](https://github.com/Nowalski/Fio/releases/download/v0.1.19/Fio-0.1.19-Corresponding-Source.zip)

<details>
<summary><b>Installing and updating</b></summary>
<br>

- **Windows installer:** a per-user MSI. It adds a Start Menu entry and offers an optional Desktop shortcut you can deselect during setup.
- **Windows portable:** extract the whole ZIP into a new folder and run `FioPlayer.exe`.
- **Linux (.deb for Debian 13 amd64):** compare `sha256sum fio-player_0.1.19_amd64.deb` with the checksums file, then run `sudo apt install ./fio-player_0.1.19_amd64.deb`. See the [Linux guide](docs/linux.md).
- **Warnings:** the Windows downloads are unsigned, so Windows may show a reputation warning.
- **Updates:** in an installed Windows copy, **More → Check for updates** looks for a release only when you ask. It downloads a release only when its signed approval matches the file, and **Install and close Fio** then opens the normal Windows Installer. Nothing runs automatically. From 0.1.3 or earlier, install 0.1.4 or later manually first. [How update verification works](docs/windows-updates.md)

</details>

## New since 0.1.9

- **macOS preview** runs on Apple Silicon with macOS 15 or later. Automated checks cover decoding and rendering. Physical display and audio testing remain limited. See the [Mac notes](docs/macos-development.md).
- **Linux:** HDR movies are tone mapped, portrait phone videos turn correctly, the screen stays on while a video plays, <kbd>Ctrl</kbd>+wheel zooms the picture and <kbd>G</kbd> jumps to a typed time.
- **Windows and Linux:** subtitles in a `Subs` folder next to the video load on their own.

## New in 0.1.9

Linux catches up with Windows, and both platforms get new viewing tools. See the [changelog](CHANGELOG.md) for everything.

- **Linux:** Frame Lab, video scopes, intro detection, scene markers, review notes, timeline previews, resume, A-B loop, a second subtitle and queue search, reorder and shuffle.
- **Hold <kbd>D</kbd>** to play at 2× until you let go.
- **Dialogue boost** lifts voices and evens out loud and quiet scenes. **ReplayGain** plays tagged music at an even level.
- **Credits skip** offers Next episode when a file's chapters name the end credits.
- **Subtitles from speech** with your own [whisper.cpp](https://github.com/ggml-org/whisper.cpp), made on your computer. Nothing is uploaded.

## Added in 0.1.8

Three viewing tools for Windows and Linux. Nothing is uploaded, and nothing changes until you choose.

<table>
<tr>
<td width="33%" valign="top"><img src="site/assets/search-lines.webp" alt="Subtitle search listing five lines with timestamps; the current line is highlighted."><br><b>Search subtitle lines</b><br><kbd>Ctrl</kbd>+<kbd>F</kbd> finds any line in a local SRT, WebVTT or ASS file, ignoring case and accents. Choose a line and Fio plays from there.</td>
<td width="33%" valign="top"><img src="site/assets/crop-after.webp" alt="A 2.39:1 picture cropped to fill the full width of the Fio window."><br><b>Crop black bars, after you check</b><br>Fio measures the frame and shows the picture area first. Apply fills more of the screen without stretching; Reset restores the full frame.</td>
<td width="33%" valign="top"><img src="site/assets/sleep-player.webp" alt="Fio with a Sleep 15 min badge in its header."><br><b>Sleep timer</b><br><kbd>Z</kbd> pauses after 15 minutes to 2 hours, or when this file ends instead of playing the next one. A badge shows the time left; click it to cancel.</td>
</tr>
</table>

## What Fio can do

| | Windows | Linux |
| --- | :---: | :---: |
| **Playback** | | |
| Subtitle search, size, position, colour and timing | ✓ | ✓ |
| A second subtitle track; <kbd>H</kbd> to hide captions | ✓ | ✓ |
| Subtitles from speech with your own [whisper.cpp](https://github.com/ggml-org/whisper.cpp), made on your computer | ✓ | ✓ |
| Audio offset, sleep timer, black-bar crop | ✓ | ✓ |
| Dialogue boost; add a separate audio file | ✓ | ✓ |
| Hold <kbd>D</kbd> to play at 2× | ✓ | ✓ |
| Skip clearly marked intros; Next episode at named end credits | ✓ | ✓ |
| Intro suggestions from matching local episodes, for you to review | ✓ | ✓ |
| Keep on top | ✓ | ✓ |
| Compact mini player | ✓ | ✓ |
| **Review** | | |
| Frame stepping and saving the current frame | ✓ | ✓ |
| Frame Lab: split view, draggable wipe, offsets | ✓ | ✓ |
| Timecoded review notes with Markdown export | ✓ | ✓ |
| Video scopes: waveform, parade, vectorscope, histogram | ✓ | ✓ |
| A-B loop; scene markers | ✓ | ✓ |
| HDR inspector and live decode readout | ✓ | ✓ |
| Seek preview on local SDR video | ✓ | ✓ |
| Timeline zoom | ✓ | ✓ |
| Optional cinema grading and brightness for SDR viewing | ✓ | ✓ |
| **Library** | | |
| Folders, M3U/PLS playlists and saved queues | ✓ | ✓ |
| Search, reorder and shuffle the queue; resume local video | ✓ | ✓ |
| Chapters and per-file bookmarks | ✓ | ✓ |
| Direct HTTP(S) media URLs (not HLS, DASH or DRM) | ✓ | ✓ |
| Optional hardware decoding | ✓ | ✓ |
| JPEG XL stills (included runtime on Windows; Debian 13's FFmpeg on Linux) | ✓ | ✓ |
| Check for updates in the app (Windows also verifies and installs the signed MSI; Linux offers the .deb for apt) | ✓ | ✓ |
| Private mode (`--private`) | ✓ | ✓ |

See the [Windows quick start](QUICKSTART.md) or the [Linux guide](docs/linux.md). The Linux column describes the official Debian 13 amd64 build.

## Frame Lab and scopes

<table>
<tr>
<td width="62%" valign="top"><img src="site/assets/split.webp" alt="Fio Frame Lab showing warm and cool versions of the same lake side by side."></td>
<td width="38%" valign="top"><img src="site/assets/scopes-demo.webp" alt="Fio Video Scopes with RGB parade, waveform, vectorscope and histogram of the sunset demo."></td>
</tr>
<tr>
<td valign="top"><b>Two cuts. One timeline.</b> Drop two videos into Frame Lab for a split view or a draggable wipe with one audio source. Step frame by frame, nudge one clip into alignment, and export timecoded notes or a frame. It isn't a nonlinear editor.</td>
<td valign="top"><b>Read the picture.</b> Waveform, parade, vectorscope and histogram while playing and in fullscreen. The HDR inspector reads source luminance on supported paused HDR10 video.</td>
</tr>
</table>

## Speed

Median time from launching each player to the first correct frame in its own window. Each player ran 22 times with its default settings, on one test PC. Lower is better.

| Player | 1080p60 H.264 | 4K24 HEVC 10-bit |
| --- | ---: | ---: |
| **Fio 0.1.8** | **270 ms** | **273 ms** |
| VLC 3.0.21 | 409 ms | 429 ms |
| MPC-HC 2.4.0 | 870 ms | 871 ms |
| ffplay 9.1 (bare decoder, reference) | 242 ms | 303 ms |

The test PC ran Windows 11 on a Ryzen 7 9800X3D with an RTX 5080, using synthetic silent clips. This measures startup only, and your PC, settings and files can differ. The [method, raw data and tool to repeat it](bench/PEER_PLAYERS.md) are in this repository.

## Local by default

- **No account:** no sign-in, ads, analytics or paid tier. Recents, resume positions and preferences stay on your computer.
- **Private mode:** `FioPlayer.exe --private` (or `fio-player --private`) plays without reading or saving those settings. Exports you ask for still create files.
- **Nothing uploaded:** subtitle search, intro suggestions, scopes and Whisper subtitles all run on your machine. Fio ships no speech model; you choose your own whisper.cpp program and model.
- **Updates on request:** Fio looks for a release only when you ask, and never in a private session.

## Build from source

**Windows.** You need:

- 64-bit Windows and PowerShell
- [Rust 1.91+ with the MSVC toolchain](https://www.rust-lang.org/tools/install)
- [NASM for Windows](https://www.nasm.us/) on PATH to build the update verifier. Run `nasm -v` to check the installation.
- [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the Windows SDK
- an x64 `libmpv-2.dll` with client API 2.6 or later, from a trusted source, with its own notices and any companion libraries it requires

Choose a build with the video and audio components you need; different runtimes can behave differently. Fio expects a self-contained runtime for the layout below and can't work out which companion binaries your distributor requires. See [third-party and distribution notes](THIRD_PARTY.md).

```powershell
git clone https://github.com/Nowalski/Fio.git
cd Fio
.\tools\build-from-source.ps1 -RuntimeDll "C:\Path\To\libmpv-2.dll"
.\dist\Fio-SourceBuild\FioPlayer.exe
```

Cargo downloads the locked Rust dependencies on the first build. The script does not fetch a playback DLL, install a system codec, change default apps or publish a binary. Keep the media DLL and its notices beside the executable.

**Linux.** See [Build and verify](docs/linux.md#build-and-verify) in the Linux guide for the tested Debian 13 setup.

<details>
<summary><b>Windows keyboard shortcuts</b></summary>
<br>

| Action | Shortcut |
| --- | --- |
| Play / pause | <kbd>Space</kbd> |
| Fullscreen | <kbd>F</kbd> or <kbd>F11</kbd> |
| Queue | <kbd>Q</kbd> |
| Search subtitle lines | <kbd>Ctrl</kbd>+<kbd>F</kbd> |
| Sleep timer | <kbd>Z</kbd> |
| Crop black bars | <kbd>C</kbd> |
| Frame Lab | <kbd>L</kbd> |
| Compare a second file | <kbd>B</kbd> |
| Step backward / forward | <kbd>,</kbd> / <kbd>.</kbd> |
| Previous / next subtitle line | <kbd>Ctrl</kbd>+<kbd>←</kbd> / <kbd>→</kbd> |
| Previous / next chapter | <kbd>Shift</kbd>+<kbd>Page Up</kbd> / <kbd>Page Down</kbd> |
| Jump to 10% … 90% | <kbd>1</kbd> … <kbd>9</kbd> |
| Leave a timecoded note | <kbd>N</kbd> |
| Preferences | <kbd>Ctrl</kbd>+<kbd>,</kbd> |
| All shortcuts | <kbd>F1</kbd> |

On Linux a few letters differ (C opens chapters and bookmarks, L also compares two videos, W toggles the wipe); see the [Linux guide](docs/linux.md).

</details>

## Contribute

Start with [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md). Use owned or properly licensed fixtures, run the relevant checks, and include paired performance evidence for hot-path changes. Every PR needs a human maintainer review before merge.

```powershell
cargo fmt --all --check
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
```

To compare Fio with other players on your own PC, use [the player comparison tool](bench/PEER_PLAYERS.md).

<div align="center">
<sub><a href="QUICKSTART.md">Quick start</a> · <a href="CHANGELOG.md">Changelog</a> · <a href="THIRD_PARTY.md">Third-party notices</a> · <a href="LICENSE">GPL-3.0-or-later</a></sub>
</div>

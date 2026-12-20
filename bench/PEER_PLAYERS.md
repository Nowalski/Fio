# Comparing Fio with other players

`bench/peer_players.py` times how long Fio and other players on the same
Windows PC take to show the first correct frame of a clip, then checks that
they keep up during playback. Anyone can run it, and the results below are
what it measured for Fio 0.1.8.

## What it measures

- **Clips:** `bench/peer_fixtures.py` makes two silent test clips with FFmpeg:
  1080p60 H.264 and 4K24 10-bit HEVC. Every frame has a barcode with its frame
  number and a checksum. FFmpeg decodes each clip separately to check every
  barcode before any player sees it. The same FFmpeg build always produces the
  same files, so the SHA-256 values in the results identify the exact clips.
- **Time to first picture:** from process start until the observer reads a
  valid barcode in that player's own window. The first frame shown must be
  from the clip's first 0.4 seconds.
  Splash screens, menus, blank frames and late starts are not counted.
- **Steady playback:** 2.5 seconds of playing. It reports the share of source
  frames seen and the frame rate seen.
- **Observer:** `examples/windows/measure_fio.rs` (`watch-peer` mode) captures
  only the launched player's window with Windows.Graphics.Capture. It does not
  capture the desktop, inject anything into players or use their APIs.
- **Order:** each round launches every player once, in a shuffled order
  (fixed seed), 22 rounds per clip. The difference from Fio is taken within
  each round, with a bootstrap 95% range. Failed launches stay in the results.

## Fairness and privacy

- Every player runs with **its default settings** and a throwaway
  `APPDATA`/`LOCALAPPDATA`/`USERPROFILE`. Fio runs with `--private --mute`.
  VLC runs with `--ignore-config` and no recent-files or network lookup.
- **MPC-HC** stores settings in the registry. The tool only runs it from a
  portable copy that has an empty `mpc-hc64.ini` beside the executable, so
  your installed MPC-HC and its settings are not used or changed.
- Windows Media Player is not included: its settings and library cannot be
  isolated from your own.
- The tool only closes windows of processes it started.
- Window sizes are each player's own default and are recorded
  (`common_outer_client`). Larger windows draw more pixels.

## Run it yourself

Windows 11 x64, Python 3.12+ and the Rust toolchain from the main README.

1. `python -m pip install -r bench/requirements.txt`
2. `cargo build --release --example measure_fio`
3. Get a complete Fio folder (portable ZIP or your own `cargo build --release`
   with the runtime DLLs).
4. For MPC-HC, copy its whole folder somewhere new and create an empty
   `mpc-hc64.ini` inside the copy.
5. FFmpeg for the clips and ffplay: set `FIO_LAB_FFMPEG_BIN` to a folder with
   `ffmpeg.exe`, `ffprobe.exe` and `ffplay.exe` (x264 and x265 enabled), or use
   the pinned build under `.runtime/ffmpeg`.
6. Close other heavy programs, then try a pilot (one launch per player and clip):

   ```powershell
   python bench/peer_players.py --exe C:\path\to\Fio\FioPlayer.exe --mpc C:\path\to\MPC-HC-copy\mpc-hc64.exe --pilot --output pilot.json
   ```

7. Drop `--pilot` and choose a fresh `--output` for the full run (about 15
   minutes). Use `--players` to choose players, `--vlc` / `--ffplay` for other
   install locations, and `--baseline` to add a second Fio build.

The tool never overwrites an existing results file. Each result records the
SHA-256 of the tool, the observer, every player executable and both clips,
plus the CPU, GPU, driver and display mode. To check the tool hash, hash
`git show <commit>:bench/peer_players.py`. Git stores it with LF line endings.

## Fio 0.1.8 results

Recorded on 17 December 2026 with the tool and observer from this change.
Raw data: [results/peer-players-fio-0.1.8.json](results/peer-players-fio-0.1.8.json).
PC: Windows 11 (build 26300), AMD Ryzen 7 9800X3D, 61.6 GiB RAM, NVIDIA
GeForce RTX 5080 (driver 621.40), 3440×1440 at 165 Hz, default decoders.
All 352 launches and steady runs succeeded.

### Time to first picture (lower is better)

| Player | 1080p60 H.264 median (p95) | 4K24 HEVC 10-bit median (p95) | Difference from Fio in the same round, median [95% range] |
|---|---|---|---|
| **Fio 0.1.8** | **270 ms** (290) | **273 ms** (286) | — |
| VLC 3.0.21 | 409 ms (427) | 429 ms (449) | +135 ms [+129, +143] / +158 ms [+153, +163] |
| MPC-HC 2.4.0 | 870 ms (944) | 871 ms (941) | +607 ms [+571, +624] / +599 ms [+586, +618] |
| ffplay (FFmpeg 9.1) | 242 ms (255) | 303 ms (319) | −30 ms [−38, −21] / +33 ms [+24, +37] |

### Steady playback

| Player | 1080p60: frames seen / rate seen | 4K24: frames seen / rate seen |
|---|---|---|
| Fio 0.1.8 | 90.7% / 54.5 fps | 100% / 23.9 fps |
| VLC 3.0.21 | 89.3% / 53.4 fps | 100% / 23.8 fps |
| MPC-HC 2.4.0 | 91.3% / 55.0 fps | 100% / 24.1 fps |
| ffplay | 90.7% / 54.5 fps | 100% / 24.2 fps |

At 60 fps, about 90% is the most the window capture can see on this PC, and it
is the same for every player. Steady playback was effectively equal.

### Reading these numbers

- Fio showed the first correct frame about 135–160 ms sooner than VLC and
  about 0.6 s sooner than MPC-HC with default settings, on both clips.
- ffplay is a bare decoder window with no interface and is shown only as a
  reference point. On 1080p its first visible frame was frame 2–3, not
  frame 0.
- Default window sizes differed: Fio 1164×736, VLC 600×420, MPC-HC about
  1920–2233 px wide, and ffplay at the video's own size.
- These are synthetic silent clips on one PC with each player's defaults.
  Your configured players, other GPUs, drivers, codecs, audio and real files
  can differ. Times are when the frame reached the player's window, not when
  it reached the physical display. They are not a general ranking of players.

VLC, MPC-HC and FFmpeg are trademarks or projects of their respective owners
and are named only to identify the software that was measured.

## Regression check: 0.1.14 vs main on a GitHub runner (2026-12-20)

The same tool, run as `--players fio baseline --pairs 22` on a GitHub-hosted
`windows-2025` runner: 4 vCPU AMD EPYC 7763, no GPU (Microsoft Hyper-V
Video, so software decoding), 22 shuffled rounds per clip, all 88 launches
succeeded. `fio` is main after PR 74 (preferred languages, sound output,
per-file track memory); `baseline` is the published 0.1.14 portable build,
with the same runtime files.

| Clip | main median (p95) | 0.1.14 median (p95) | 0.1.14 minus main, same round [95% range] |
|---|---|---|---|
| 1080p60 H.264 | 369 ms (379) | 365 ms (372) | −2.9 ms [−11.5, +2.5] |
| 4K24 HEVC 10-bit | 915 ms (946) | 906 ms (939) | −5.4 ms [−14.0, +3.5] |

Both ranges include zero: no measurable startup change. The runner has no
GPU, so its absolute times are much slower than the PC above and must not be
compared with them; steady 4K playback could not keep up there for either
build. The 0.1.8 table above is still the published comparison with other
players; repeating it needs the same PC.

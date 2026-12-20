# Linux playback bench

`FioPlayer --bench SECONDS -- FILE` plays one file privately and muted, then
prints one JSON line about this process:

- `paint_ms_*`: time spent painting each frame on the GTK thread. While
  painting, the window can't react to input.
- `paint_gap_ms_*`: time between paint starts, which shows the presented
  cadence. For 24 fps it should sit near 41.7 ms.
- `cpu_percent_of_one_core`: user plus system time of the Fio process.
- `frame_drops`, `decoder_drops`, `delayed_frames`: mpv's counters.

It measures one build on one machine. To compare builds, follow
[the performance gate](PERFORMANCE_GATE.md): paired, balanced runs of exact
binaries with the same fixtures.

## Frame scheduling (software renderer)

Before this change, the software renderer asked libmpv to block until each
frame's display time *inside* the GTK draw callback. That left the UI thread
waiting about 39 ms of every 41.7 ms frame. Fio now reads the next frame's
target time, waits on a GLib timer, and paints without blocking.

Evidence, recorded 2026-12-17. This is a limited environment, so it is
indicative only and not a release claim:

- Ubuntu 24.04 container, 4 vCPU Xeon @ 2.1 GHz, Xvfb 1920x1080, software renderer.
- libmpv 0.37 with local-only compatibility edits that are not in the repository.
- Generated `testsrc2` 1920x1080 24 fps clips, 40 s long: H.264 (sha256 `4dfa92e827ce7264…`) and HEVC (`1e1cda361bd6752b…`).
- 12 s per run, ABAB/BABA order, 6 runs per side per clip. That is fewer than the gate's 12 pairs per order.

| clip | build | paint p50 / p95 ms | gap p50 / p95 ms | CPU % | drops |
|---|---|---|---|---|---|
| H.264 | before | 39.1 / 39.6 | 41.7 / 42.4 | 24.7 | 1 |
| H.264 | after | 2.1 / 3.7 | 41.7 / 42.6 | 24.7 | 1 |
| HEVC | before | 39.3 / 39.9 | 41.8 / 42.8 | 29.2 | 1 |
| HEVC | after | 2.0 / 3.8 | 41.7 / 42.9 | 29.2 | 1 |

Cadence, drops and CPU are unchanged within this run. The UI thread is free
for about 37 ms more per frame. libmpv 0.37 reports the frame target in
nanoseconds rather than its documented microseconds. Fio picks the unit that
lands nearer the current clock, and caps any wait at 250 ms.

## 0.1.14 vs main after PR 73 (recorded 2026-12-20)

A check that this round's features (sound output list, track memory, recent
files, preferred languages) didn't cost playback time. Same container setup
and clips as above (H.264 clip regenerated, sha256 `ad298c07ed2cee0b…`; HEVC
`1e1cda361bd6752b…`), Xvfb 1920x1080, software renderer, 12 s per run,
ABAB/BABA order, 6 runs per side per clip. Medians:

| clip | build | paint p50 / p95 ms | gap p50 / p95 ms | CPU % (range) | drops |
|---|---|---|---|---|---|
| H.264 | 0.1.14 | 2.1 / 4.2 | 41.7 / 43.1 | 27.3 (26.0–28.2) | 6 |
| H.264 | main | 2.1 / 4.3 | 41.7 / 43.0 | 26.7 (25.3–29.3) | 6 |
| HEVC | 0.1.14 | 2.0 / 4.0 | 41.7 / 43.2 | 32.4 (29.2–34.2) | 1 |
| HEVC | main | 2.0 / 4.3 | 41.7 / 43.1 | 31.6 (28.9–34.4) | 1 |

No measurable difference: every median sits inside the other build's range.
This is a regression check in a limited environment, not a speed claim.

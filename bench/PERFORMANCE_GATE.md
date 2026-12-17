# Fio performance gate

Protect real playback, not just the process launch. Hosted CI runs correctness checks; do not use shared CI timing as performance evidence.

## Measure the changed workload

- Startup: time from fresh process spawn to the first correctly decoded marked picture. Arm capture before launch, reject stale data, and verify later frames move. Distinguish a cold cache, a warm filesystem cache and same-process reopen.
- Seeking and stepping: time until the correct frame is observable at the expected PTS. Cover constant and variable rate where relevant. A requested timestamp or decoder event alone is not a check.
- Sustained playback: real cadence, separate decoder/output drops, and CPU/GPU cost when available. Measure requested diagnostics on and off, especially changes to hidden work. Keep audio, subtitles and quality equivalent.

## Pair the data

Keep the exact baseline executable/runtime and fixture hashes. Record both commits, platform, OS, power profile, output dimensions, refresh, actual decoder/renderer, codec, color pipeline, cache state, capture cadence, audio/subtitle policy and launch settings. Predeclare and balance paired AB/BA order with at least 12 valid pairs per order (24 per case). Do not run competing players or choose only the cleanest attempts. Keep failures and report median, p95 and paired uncertainty per clip.

Use [the fixture generator](fixtures.py) and [frame verification matrix](verify.py) on Windows to verify frame IDs and source timestamps. They do not measure monitor response or calibrated HDR. Store raw host-specific timing and private clips outside public paths.

Treat a reproducible startup or seek slowdown of at least 10% and 10 ms as a material regression; review p95, cadence and drops separately. Uncertainty that crosses the budget is inconclusive, not a pass. Retry in a controlled environment or explain the limited evidence. A wrong frame or a broken required workflow blocks a change regardless of speed. The maintainer reviews underlying evidence before merge.

For a machine-checkable report use [the paired benchmark schema and validation command](PERFORMANCE_GATE_SCHEMA.md) once you have real observations. The gate requires a predeclared capture plan, balanced order and exact visual or signal correctness in every pair. It does not launch Fio or invent timing evidence.

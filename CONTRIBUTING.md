# Contributing to Fio

Small, well-tested improvements are welcome. Follow [AGENTS.md](AGENTS.md), whether or not you use a coding agent.

1. Describe the expected and actual behavior, your Fio and runtime versions, and the OS and architecture. A small synthetic example beats a large recording. Keep changes focused and add a regression check.
2. Exercise the real entry point. For UI work, note normal, compact or fullscreen coverage and verify focus/keyboard use. For playback, independently check the decoded or displayed picture and timestamp. For the site, check mobile/desktop, project-relative links, keyboard and reduced motion.
3. Run:

~~~sh
cargo fmt --all --check
cargo test --all-targets --locked
cargo clippy --all-targets --locked -- -D warnings
~~~

Report skipped or unavailable checks. Unit tests on a hosted runner do not verify actual playback on all devices.

## Rights and privacy

Only submit material you created or can redistribute with Fio. Include exact upstream source/revision, compatible terms and attribution for code, dependencies, art and media. Do not copy closed code, unlicensed screenshots, clips, icons, fonts or music. Prefer project-owned or synthetic fixtures. Keep corresponding source and notices for compiled dependencies. Exclude real footage, secrets, full private paths, settings and signed network URLs from public logs and screenshots.

## Performance

For changes to startup, decode, rendering, seeking or recurring UI work, follow [the performance gate](bench/PERFORMANCE_GATE.md). Compare the same machine, media, active renderer/decoder, quality and settings. Measure first decoded picture, not when the window appears, and preserve failed trials. An unavailable benchmark is not a green check. To compare Fio with other players installed on your PC, see [the player comparison](bench/PEER_PLAYERS.md).

## Manual review before merge

Every pull request, including bot, dependency and AI-assisted contributions, needs a real Fio maintainer to review the final diff, tests and any license/provenance evidence. Outside contributors cannot review their own PR on the maintainer’s behalf. Changes after review need another look. Green checks do not approve a PR and auto-merge is not permitted. The maintainer reviews installers, update verification, binary dependencies, release workflows and licenses as separate concerns.

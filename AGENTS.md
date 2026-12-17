# Working on Fio

These instructions apply to human contributors, coding agents and automation. Start with [CONTRIBUTING.md](CONTRIBUTING.md).

## Keep changes reviewable

- Work on a branch and open a focused pull request. Do not push to the default branch, change rulesets, publish binaries, or use release credentials on a contribution task.
- Preserve playback defaults, privacy, existing shortcuts and platform boundaries. Add a regression test when changing behavior and say what you could not test.
- A Fio maintainer personally reads the final diff and evidence before merging any PR. For outside contributors, that person cannot be the author. AI or bot review, green CI, and an earlier approval of a different revision do not count. Do not use auto-merge.
- Never commit credentials, signing keys, private paths, settings, personal footage, production data or unreviewed binaries.

## Respect rights and provenance

- Submit original material or material you can redistribute under terms compatible with Fio. Do not copy proprietary code, artwork, icons, fonts, footage, music or examples without a compatible grant. Publicly visible is not the same as licensed.
- Prefer generated fixtures or original assets. For every third-party addition, record the exact upstream source and version, license, attribution, and any corresponding-source or redistribution requirements. Keep the actual notices with the material.
- A dependency, runtime or binary contribution needs a reproducible recipe or reviewable provenance, pinned inputs and licensing review. No opaque codec packs or nonfree FFmpeg configuration. A license for an implementation does not settle patent rights.

## Verify before review

- Run formatting, locked tests and strict Clippy. Report which operating system, architecture and runtime you exercised.
- Check a decoded frame or other independent output for playback claims. Window creation, an engine timestamp and a subtitle drawn over black are not evidence of correct video.
- Follow [the performance gate](bench/PERFORMANCE_GATE.md) for hot-path changes. No speed claim without comparable real playback and repeated evidence. Do not lower quality or trade away subtitles, audio, privacy or support to make a number smaller.

One release version comes from Cargo. Release assets, shared platform support and website download availability are maintainer decisions. See [the platform release gates](docs/platform-release-gates.md).

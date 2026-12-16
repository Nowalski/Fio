# Contributing to Fio

Start in [the README](README.md) for Windows build setup and local test commands. Format Rust, run unit tests and Clippy, and note which runtime you used to exercise desktop changes. A small synthetic fixture, clear expected result and actual result help more than a large recording.

For display changes, state whether you exercised regular, compact, or fullscreen layouts. For playback changes, verify a visible frame or an independent rendered result rather than relying only on an engine's reported clock. Include a compatibility caveat instead of claiming support for a format or platform you did not test.

Fio does not need private clips, full file paths, settings files, or signed stream links to investigate a bug. Redact these from logs and screenshots before attaching them to a public issue.

The website is plain static HTML, CSS and JavaScript in `site/`. It uses relative asset URLs for the GitHub Pages project path. Review desktop and phone widths, keyboard navigation, and reduced motion before changing it.
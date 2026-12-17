# Changelog

## 0.1.7 - automatic intro suggestions on Windows

- Fio now looks for matching intros automatically when an eligible local episode opens. Review suggestions under Chapters (Ctrl+J); Fio never saves or skips automatically.
- Turn the feature off in Preferences → Playback → Find intros automatically. Manual scanning still works when automatic scanning is off. Private Mode does not scan.
- The Debian package shares the version; automatic episode scanning is Windows-only.

## 0.1.6 preview - viewing controls

- Correct a video's display ratio without resizing the player. Original restores the source; Matte framing still fits the picture without stretching or cropping.
- Open embedded chapters from the video menu, the timeline, or Ctrl+J. A conservatively recognized, explicitly named opening chapter gets a Skip intro overlay.
- Adjust subtitle text size and each text track's vertical position in Subtitle appearance. Preferences are stored locally; image subtitles and authored positioning may behave differently.
- Save, jump to and remove bookmarks for a local video. They are not shared with private sessions.
- Import timed scene annotations with opt-in warning or best-effort skipping. The player does not detect scenes from an age rating or guarantee that unmarked or transitional frames are hidden.

## 0.1.5 — live stream controls

- Live network playback shows a steady Live indicator and elapsed listening time instead of a seek bar that changes as the buffer fills. Seekable network files retain their normal timeline.
- Choose Rejoin live to open a fresh connection after a delay. This keeps your pause and mute settings. The station can still have its own broadcast delay.

## 0.1.4 — reliable updater verification

- Fetch the GitHub Actions approval as a dedicated release asset. GitHub's current attestation list no longer includes the inline proof Fio 0.1.3 expected.
- Retain exact installer size, digest, project identity, update-track, and MSI product verification. In-app updates never run automatically.

## 0.1.3 — verified download and install

- Installed Fio can download a newer verified MSI inside the app. Choose **Install and close Fio** to start the normal Windows setup after saving preferences and handling unsaved notes.
- Public release approvals use GitHub Actions signing and Sigstore verification. Older, portable, or unattested builds continue to use manual downloads. This does not enable background updates.

## 0.1.2 — update checks and installer shortcut

- **More → Check for updates** checks the selected track on the official GitHub repository and can open a newer release page. It never downloads or runs an unsigned installer.
- Updating from 0.1.1 requires one manual download. This release does not enable automatic updates. Stable and Nightly preferences are separate from what is installed, and no check runs in private mode.
- The Windows installer adds an optional per-user Desktop shortcut, selected by default. The existing Start Menu entry and portable workflow are unchanged.

## 0.1.1 — first Windows release

- Bundled Windows x64 playback with a per-user MSI and a portable ZIP.
- Independently built mpv/FFmpeg runtime with explicit Direct3D 11, WASAPI and subtitle support. No copy of the disputed private runtime is reused.
- Matching source archive, complete notices, and SHA-256 checksums beside the downloads.
- No signed automatic updater yet. Windows downloads are unsigned; macOS and full Linux desktop builds are not offered.

## 0.1.0 — first source release

### Playback

- Native Windows interface with compact audio, fullscreen controls, local queues, shuffle and resume.
- Audio and subtitle selection, a second text subtitle track, playback speed, fit controls, and a Cinema look for eligible SDR playback.
- Windowed timeline zoom, chapters, loop ranges, and in-memory thumbnails on eligible local SDR video. Hovering never seeks the main window.
- Direct HTTP(S) media opened by request. Adaptive streaming and DRM are out of scope.

### Frame Lab

- A/B playback with just A’s audio, side-by-side and wipe views, frame stepping, and B timing offset.
- Timecoded notes, PNG frame exports, and JSON reports. Dirty notes get explicit save/discard/keep-editing choices.

### Release reliability

- New preferences no longer overwrite unrelated changes from another window; closing an older window cannot repopulate cleared history.
- Expired or superseded thumbnail requests no longer occupy separate decoder lanes on a media change. A slow preview at one time does not block the whole file.
- Windows 11 x64 is the primary desktop lane. Linux X11 playback is experimental.
- Source only: no official Windows packages or signed update feed.

Earlier internal previews used different version numbers. If you already tried one, build or extract into a new directory; the updater will not treat 0.1.0 as an upgrade from a higher internal version.
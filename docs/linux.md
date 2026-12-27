# Fio on Linux

Fio has a native GTK 3 desktop app for Linux. The official `.deb` is built and
tested for **Debian 13 amd64**. It uses the system's libmpv 0.38+ (client API 2.3 or later), GTK, Cairo, OpenGL and sound stack.
Fio does not ship a private codec pack on Linux. The graphical session can use
X11 or Wayland. The Linux package uses software decoding and
a Cairo display surface by default. Available formats depend on the installed
libmpv. **Hardware decoding** is opt-in under **Settings** in the menu (≡). It uses
mpv's copy-back modes (VA-API, VDPAU or NVDEC, whichever the driver offers),
so frames still reach the Cairo surface; the menu shows the decoder in use, or
says software when the GPU can't decode the file. It is not part of the
Debian 13 test matrix yet, so turn it off if a file looks wrong.
`--experimental-opengl` is for renderer developers only; certain Mesa contexts
produce black or corrupted frames even when captions and playback advance.
Restart without that flag or use `--software` for ordinary playback.
HDR10 (PQ) and HLG files are tone mapped to SDR on the software surface with
FFmpeg's `zscale` and `tonemap` (Hable) filters, so highlights and bright colors
are compressed instead of clipped. The picture is tone mapped at up to
1920 × 1080 and then scaled to the window. This costs CPU: in a 4 vCPU
2.1 GHz test container a 1080p HDR10 test clip went from about a quarter of
one core to about one core, with no dropped frames.
Do not confuse `fio-player` with the unrelated `fio` disk benchmark.

## Install an official package

Download the `.deb` and checksums from the [same release](https://github.com/Nowalski/Fio/releases/latest). Replace `VERSION` with the version you downloaded and run:

```sh
sha256sum fio-player_VERSION_amd64.deb
```

Compare the printed hash with the entry in the release checksums. Only install if they match:

```sh
sudo apt install ./fio-player_VERSION_amd64.deb
fio-player
```

Use **Fio Player** in the application launcher or **Open With** in a file
manager. Default apps are not changed. To update, install a newer package;
to remove it use `sudo apt remove fio-player`. This is not an APT repository.
Ubuntu 24.04’s stock libmpv 0.37 is too old. No support for arbitrary distro
versions or CPUs is implied.

## Everyday playback

- Open files, a folder, a local M3U/PLS playlist, or a saved Fio queue. Drop
  local files onto the window, or start with `fio-player -- movie.mkv`.
- The queue (**Q**) can be searched by file name. **Move up** and **Move down**
  change where the playing file sits, **Shuffle** mixes the files after it, and
  **Repeat** starts again at the first file after the last one.
  Click a file to play it; the cross at its right takes it out of the queue
  without deleting it. **Add next files from this folder** adds the files that
  follow the playing one, such as the rest of a season. For
  interlaced recordings, turn on **Deinterlace** in the menu; it resets with
  the next file.
- Desktop media widgets, media keys and Bluetooth headsets can play, pause,
  skip and seek while Fio is in the background (MPRIS, as
  `org.mpris.MediaPlayer2.fio`). They see the file name, or "Private playback"
  in private playback; no path is shared.
- Local files resume where you stopped; **Home** starts over. Positions are
  kept per file in `$XDG_STATE_HOME/fio-player/resume-v1` and are not read or
  written in private playback.
- **Recent files** sits at the top of the menu (≡), with **Clear**. The start
  screen offers **Continue at 12:34 · title** for the newest file you didn't
  finish. A file that was moved or deleted leaves the list when you pick it.
- **S → Preferred languages** chooses the audio and subtitle language Fio picks
  first, and **S → Sound output** the speakers or headphones it plays through.
  Both can be set before opening a file. If the chosen output isn't connected,
  Fio says so and uses the system default.
- Fio remembers the audio track, subtitle track (or subtitles off) and timing
  offsets you changed in each file, and puts them back next time. Only what you
  changed is kept, so other choices keep following the preferred languages.
- **Ctrl+C** copies the frame on screen to the clipboard.
- **Ctrl+O** opens files, **Ctrl+U** a direct HTTP(S) stream, **Q** the queue.
  No automatic URL loading from dropped text, playlists or command-line input.
  HLS, DASH and DRM are outside the supported set.
- **Space** pauses, **Left/Right** seek, **Shift+Left/Right** seek 30 seconds, **Ctrl+Left/Right** jump to the previous or next subtitle line, **Ctrl+[ / Ctrl+]** move subtitles 100 ms earlier or later, **Shift+Page Up/Down** to the previous or next chapter, **1** to **9** to 10% to 90% of the file,
  **comma/period** step frames, **F** toggles fullscreen, **Esc** exits
  fullscreen, **Up/Down** adjust volume, **M** mutes, and holding **D** plays at 2× until you let go. The volume control
  is per-player, starts at 75% and is remembered between launches (a launch never starts above 100%). It can exceed 100%, which can clip, and changing it unmutes.
- While a video plays, Fio asks the desktop to keep the screen on (over D-Bus,
  `org.freedesktop.ScreenSaver` or GNOME's session manager) and lets go when
  you pause or it ends. Audio files don't hold the screen.
- **S** (or **A**) opens audio and subtitle selection, external captions, subtitle size and
  position. Subtitles named like the video are loaded on their own, also from a
  `Subs`, `Subtitles` or `Sub` folder next to it. Bitmap or authored styles may ignore these adjustments. A second
  text subtitle can be shown at the top, and **H** hides or shows both.
- **S → Generate subtitles with whisper.cpp…** makes a subtitle track with your own
  [whisper.cpp](https://github.com/ggml-org/whisper.cpp) `whisper-cli` and a
  model file you choose. Fio decodes the audio to a private temporary 16 kHz
  WAV, runs the program on your computer, loads the result as **Whisper
  (local)** and removes the temporary files when the job closes. To keep
  a copy, choose **S → Save generated subtitles as SRT…** before switching
  files or starting another transcription. Fio ships no speech model and
  uploads nothing.
- **C** (or **Ctrl+J**) shows chapters and bookmarks. **R** repeats the playing file. **Ctrl+B** stores a bookmark for the exact
  local cut. **Skip intro** appears for explicitly named opening chapters with
  a bounded end. When a chapter late in the file is named as end credits,
  **Next episode** (or **Skip credits**) appears; nothing skips
  by itself unless you turn on **Skip end credits automatically** in the menu's
  **Settings** tab.
- **C → Find intro using episodes in this folder…** compares the start of up
  to five episodes of the same season (names like `S01E09` or `1x09`) and proposes a
  repeated section. **Use current chapter as intro…** drafts the playing
  chapter instead. Review the range before choosing **Use as intro**. This
  saves an Intro marker for this file outside private playback. Scans run
  only when you ask, including on network or FUSE mounts, and are unavailable
  in private playback. **Skip intros automatically** is a separate setting,
  off by default. See [Local intro suggestions](local-intro-scan.md).
- The menu (≡) has six tabs: Playback, Picture, Sound, Tools, Settings and Help.
  **[** and **]** step the speed; **Page Up** and **Page Down** change file.
  **G** jumps to a typed time and a click on the clock shows the time left, and its tooltip when the file ends; **Ctrl+Shift+O** opens a folder, **Ctrl+L**
  adds files to the queue and **Ctrl+S** saves the current frame (**Ctrl+C** copies it).
  **F1** or **/** shows shortcut help; **Alt+M** or **Shift+F10** opens the menu and **Ctrl+,** its **Settings** tab; **I** shows the live decode readout; **Ctrl+Q** closes Fio.
- **Ctrl+F** (or **Search lines…** under **S**) searches the lines of a
  local SRT, WebVTT or ASS/SSA file, ignoring case and accents. Choose a line
  to jump to its time or **Copy line** to copy just the words. The times
  account for subtitle delay and speed. You can also search the selected text track in a local MKV
  (SubRip, ASS or SSA) or a standard MP4/MOV (timed text). Fragmented MP4,
  complex edit lists, compressed or laced MKV subtitles and picture captions
  are unsupported. When Fio falls back to an external file, it labels the
  search results with the source. Nothing is uploaded.
- **Z** opens the menu at the **Sleep timer**: pause after 15 minutes
  to 2 hours, or when this file ends instead of moving to the next one. A
  **Sleep** badge in the top bar shows the time left; click it to cancel. The
  timer only pauses Fio and is not saved.
- **Timeline zoom**: the mouse wheel over the seek bar zooms the timeline
  around the pointer, Shift+wheel pans and Ctrl+0 (or a middle-click on the
  seek bar) shows the whole file again. A click on the picture plays or pauses;
  a double-click toggles fullscreen.
  Ctrl+wheel over the picture zooms it around the pointer (up to 16×); drag
  to move a zoomed picture and press 0 to fit it again. A new file starts fitted.
  The end of the bar shows the visible range. Zoom never changes playback.
- **Stills**: JPEG, PNG, WebP, AVIF, TIFF, GIF and **JPEG XL** open like
  video when the system FFmpeg can decode them. Debian 13's FFmpeg includes
  JPEG XL (libjxl).
- **Ctrl+V** opens a copied file, path or web address. **Tools → Copy current
  time** puts the exact position on the clipboard, and **Save** in the queue
  writes an M3U8 playlist when the name ends in `.m3u8`.
- **Sound → Stereo mix** mixes surround sound down for two speakers.
- **Compact audio window**: while music or another audio-only file plays,
  the window shrinks to a small now-playing player with the same controls,
  then returns to its earlier size when video plays. It leaves maximized and
  fullscreen windows alone. Turn it off under **Settings** in the menu; the choice is
  remembered outside private playback.
- **Settings** in the menu, like Preferences on Windows: **Play next
  automatically** (continue through the queue), **Remember recent files**
  (turning it off clears the list) and **Resume from saved time**. Private
  playback keeps no history.
- **Viewing look** in the menu adds the Cinema grade and a brightness
  trim (−30 to +30) to local Rec.709 SDR movies, as on Windows. **Original**
  turns both off. HDR files, streams and Frame Lab always show original
  colors. The look runs as FFmpeg filters in software, so very large videos
  can need more CPU while it is on.
- **Crop black bars** in the menu measures the current frame and shows
  the picture area before anything changes. **Apply** fills more of the window
  without stretching; **Reset** shows the full frame. The crop is for this file
  only and is not offered for rotated video.
- **S → Subtitle timing** shifts subtitles by 0.1 s, the menu's
  **Audio offset** moves audio by 50 ms, and **Keep on top** floats the window (on X11;
  Wayland leaves that to the window's own menu).
  Under **S**, **Previous line now** and **Next line now** shift the timing so
  that line shows at this moment, and **Copy line** copies its text.
  The list beside it sets the subtitle speed, for subtitles made for another
  frame rate.
  Offsets you set are remembered for that file only. **Add file…** beside the audio list loads a
  separate audio track.
- Rest the pointer on the seek bar to see a small preview frame of that
  moment. A separate, silent decoder makes it for local SDR video (it needs
  FFmpeg 7.1 or later, as in Debian 13), keeps a few frames in memory only and
  closes after a few idle seconds.
- **Dialogue boost** (under Audio offset) lifts voices and evens out loud and
  quiet scenes with FFmpeg's built-in audio filters. It is off by default and
  remembered outside private playback. **ReplayGain** below it uses the volume
  tags in music files, so songs play at an even level.
- **A-B loop** in the menu repeats the range between the two points
  you set; **Clear** stops it. Loops reset for each file.

- **Ctrl+I** (or **Video scopes** in the menu) opens a separate
  window with the RGB parade, waveform, vectorscope and RGB histogram of the
  playing picture, plus mean and peak luma, the decoded format and any HDR
  light-level tags. Samples come from libmpv's in-memory scaled picture, at
  most about seven a second; nothing is saved. They are not source or display
  measurements.
- **HDR inspector**: in the scopes window, pause on a frame of a tagged
  BT.2020 PQ (HDR10) file and choose **Measure source nits**. A separate,
  silent decoder reads that frame before tone mapping and reports the minimum,
  linear average and peak in nits; the waveform and histogram then show source
  PQ from 0 to 10,000 nits. HLG and SDR have no absolute source nits. The
  Windows per-pixel pointer readout isn't included.
- **Live decode readout** in the menu shows the active decoder (CPU
  or GPU), video and audio bitrate, frame rates, demuxer cache and dropped
  frames over the video, sampled twice a second only while it is on.

- **L** or **B** (or **Frame Lab: compare with…** in the menu) opens a second
  local video as B. A keeps the audio and timeline; B is muted, follows A and
  shows the exact frame while paused. **W** switches between side by side and
  a wipe with a movable divider; Shift+Left / Shift+Right move the divider.
  Minus / = nudge B by 10 ms, Shift+minus / Shift+= (+) by one frame, and
  0 or **Reset** puts it back. **Swap** exchanges A and B and **Close B** leaves Frame
  Lab. Where A + offset falls outside B's length, B goes dark instead of
  holding a stale frame. **N** (or **Note** in the Frame Lab bar) captures
  the time when you start a note. Each file keeps its own draft in memory.

- **Review notes** are under Chapters (the bookmarks button). Select a note
  and choose **Edit** to change the words while keeping the original time.
  To move it, seek to the new frame and choose **Use current time**, then
  **Update**. **Discard draft** leaves the submitted note unchanged.
  Finish or discard the draft before exporting this file’s notes as Markdown.
  Drafts disappear when you quit. Outside private playback, Fio keeps a
  recovery copy of submitted notes that were never exported. Export your
  notes yourself to choose where the finished copy lives.

- **Scene markers** live under Chapters (the bookmarks button). Choose **Mark
  start**, then **Mark end and add** to save a warning marker for this exact
  file; an accepted intro is saved as an Intro marker, so Skip intro comes back
  next time. **Warnings** are off until you choose **Warn and let me skip**
  (a Skip scene button) or **Skip automatically**. A manual-jump marker shows a
  button and never moves by itself. **Import…** and **Export…** use the same
  JSON as Windows, without your media path. Imports open as a preview
  with warnings off. **Cancel** restores your markers. **Replace** saves
  the preview over the current set. Private playback keeps markers only
  until you close the file.

**Check for updates** (in the menu, under **Help**) asks GitHub for the latest stable
release, only when you click it, using the system's libcurl. When a newer
version exists it offers that release's `.deb`; download it, compare its
checksum and install it with `sudo apt install ./fio-player_VERSION_amd64.deb`
as above. Fio never installs packages itself, and the Linux package has no
signed approval record like the Windows MSI.

There is no Windows taskbar integration in this Linux build, and intro scans
never start on their own. It does not promise content warnings, automatic
scene classification, HDR output accuracy or frame-perfect review parity.

## Privacy

Fio's Linux bookmark store contains timestamps keyed by local file identity and
modification details, not the file's path or a stream URL. Changed cuts do not
reuse old positions. Files live in `$XDG_STATE_HOME/fio-player/bookmarks`
(default `~/.local/state/fio-player/bookmarks`). `--private` disables reading or
writing these bookmarks. Volume and caption size are kept in
`levels.json` in the same folder; `--private` neither reads nor writes it. The
same goes for `recent.json` (recent file paths and where they stopped),
`languages.json`, `audio-device.json` and the per-file track choices in
`tracks-v1`, which are keyed like bookmarks.
Explicit queue and image exports still create files;
queue files contain absolute paths. GTK, the desktop and playback components may
manage their own caches and file chooser state.

## Build and verify

Use an official Rust 1.91+ toolchain that supplies
its standard-library notices under `share/doc/rust/COPYRIGHT-library.html`,
Python 3.11+, and Debian 13 development packages:

```sh
sudo apt install build-essential binutils libgtk-3-dev libgl-dev libegl-dev libmpv2 librsvg2-common desktop-file-utils ffmpeg
cargo test --locked --bin FioPlayer
cargo clippy --locked --bin FioPlayer -- -D warnings
python3 tools/desktop-fixture.py /tmp/fio-marker.mp4
cargo run --locked --bin FioPlayer -- --probe /tmp/fio-marker.mp4
cargo run --locked --bin FioPlayer -- --smoke /tmp/fio-marker.mp4
python3 tools/build-linux-release.py
```

The first marker check observes pixels using the software renderer offscreen;
the second needs a real GTK session, checks progress and render callbacks, and requires
colored pixels in the active video layer. Use the provided fixture, not a
monochrome clip; headings, position counters and subtitles alone cannot pass.
These are different checks. Exercise the extracted or installed package too.
The packager defaults to `~preview1`; `--stable` is for the approved clean
source tree with the matching version. It does not publish, install, or fetch a
private runtime. Release the exact Fio source, locked Rust dependencies,
licenses, and build scripts alongside the package. The package also carries the
compiler-identified Rust standard-library notices; the packager refuses an
absent notice or a different standard library. Distro libraries are supplied
by corresponding distribution repositories.

The application is GPL-3.0-or-later. See LICENSE, the package copyright file,
and the corresponding source for third-party material.

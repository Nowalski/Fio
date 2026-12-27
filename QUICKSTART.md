# Fio Player · Windows quick start

Install the Windows MSI, or extract every file in the [portable ZIP](https://github.com/Nowalski/Fio/releases/latest) before running **FioPlayer.exe**. Keep the runtime libraries beside the executable. The MSI is not Authenticode-signed, and Fio never installs updates automatically. Fio itself needs no account, browser, or server for local playback. [Build from source](README.md#build-from-source). Using Linux? See the [Linux guide](docs/linux.md) for the Debian 13 amd64 package and Linux controls.

### 15-second demo

On Windows, the welcome screen shows **Try the Frame Lab demo**. It opens the two short clips `Fio-Demo-A.mp4` and `Fio-Demo-B.mp4` that sit beside **FioPlayer.exe**. Click it, then press the period key twice to reach 80 ms. A shows picture 2, B shows picture 1. Click **B +10 ms** four times. Both now read 2. Try **W** and drag the divider. The same sailboat appears in two grades, Amber and Lunar. The upper-right number is the decoded frame. In the wide split view the B timing buttons are above the video.

### Cinema

Open a file or folder, or drag local media onto the window. Use Ctrl+O to replace the queue, Ctrl+Shift+O to open a folder and Ctrl+L to append. Q shows the searchable queue. Double-click an item to play it. Page Up / Page Down change files. If a queued file cannot be played, **Play next file** lets you continue without opening the queue again.

- Space pauses. F, F11, Alt+Enter or double-click toggles video fullscreen. **Move the mouse** or **press Tab** to reveal fullscreen playback controls. The bar hides when idle, but stays while you scrub, use a menu or navigate with Tab. Click the clock to toggle elapsed or remaining time. **Esc** or the exit icon comes back.
- Left / Right seek five seconds; with Shift, thirty. Home starts over.
- Hold **D** to play at 2× while the key is down; letting go returns to your speed. It does nothing while paused, in A/B review, or when you already play at 2× or faster.
- **Dialogue boost** makes speech easier to follow in loud films. Turn it on in Sound and volume (**V**) on Windows, or in the playback menu on Linux.
- When a chapter is named **End Credits** (or Credits, Outro, Ending), a **Next episode** button appears while it plays. If a scene follows the credits, the button says **Skip credits** and goes to that scene instead.
- **Generate subtitles with whisper.cpp** (Subtitles menu) transcribes speech on your computer. Install [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and download a model such as `ggml-base.bin`. Select the program and model when prompted. Playback continues while it works. Choose the command again to stop it. To keep the transcript, choose **S → Save generated subtitles as SRT…** before switching files or starting another transcription. Private sessions keep program and model choices only in memory.
- **Sound and volume** (Windows, V) distinguishes the file’s audio layout from the player’s negotiated output stream. If audio drops after switching devices, use **Reconnect audio output** to reopen Fio’s current output without reloading the media or changing Windows volume. It restores the paused position for seekable audio-only files and adds no forced seek during video, live, or playing media. The action is unavailable while comparing.
- **Keep on top** (Windows): right-click the player or open More and select Keep on top to float this window above normal windows. It is off for each new window, works in compact audio mode, and is temporarily suspended in fullscreen. Press Shift+F10 to open the player menu without a mouse.
- Windows media keys follow the active Windows media session. Fio supplies Play, Pause, Previous, Next and Stop after a file has loaded. Hover over Fio on the taskbar for Previous, Play/Pause and Next while the window is minimized. Windows, not Fio, decides which running media app receives the keyboard controls.
- **Queue (Q)** shows the exact **Up next** file. Use **Play next** to advance, or select a row and use **Play selected**. If you filter the queue and no row is selected, **Play first** or Enter starts the first match. If a queued file was temporarily unavailable, restore it and use **Retry selected**.
- **Shuffle** mixes the queue without changing the displayed or saved list. **Previous** retraces what played in the current pass. A manual jump starts a new pass; **Repeat queue** loops the current shuffled order. Turn Shuffle off anytime to continue in list order. Repeat file (R) still takes priority. **More → Playback options → Queue and playback order** has the same shuffle, repeat and automatic-advance settings.
- Scroll or Up / Down adjusts volume. M mutes. [ and ] change speed.
- Ctrl+wheel zooms; drag to pan. 0 resets. Click the loop-arrow icon or press **R** to toggle **Repeat file**; the icon highlights and gains a dot when on, and its tooltip says On or Off. This loops the current file, not the whole queue. Press Play at the end to play it again once when Repeat is off. For a smaller section, set a loop range from More.
- A picks audio, S picks subtitles, appearance and timing; Ctrl+J lists embedded chapters. In S, use **Appearance: size and position** to resize text or move the primary/second subtitle vertically. **Second subtitle (top)** selects a second text language and adjusts its timing. Turning off the main subtitles turns both off. Secondary styling can differ from the source; bitmap tracks are excluded from the second position. Drop a matching subtitle file onto the open video.
- I opens Playback Doctor. Export the compact JSON for debugging. It omits filenames and paths. A reported output transfer is not proof the monitor is in HDR.

### Zoom and loop a timeline

Rest the mouse on the windowed seekbar to see a small source thumbnail for supported local SDR videos. Hovering never seeks or pauses the playing video. Fullscreen, audio, HDR, network streams and A/B review keep time-only hover where a seekbar is available. Right-click the seekbar and clear **Show thumbnail previews** if you'd rather always see just the time.

Scroll **over the seekbar** to zoom around the pointer. Shift+scroll or horizontal scroll pans a zoomed range. Middle-click the seekbar or press **Ctrl+0** to reset the timeline. Bare **0** still resets only picture zoom. Windowed and fullscreen views share the range; opening another file resets it.

Right-click the seekbar for **Jump**, **Chapters**, zoom, and loop markers. **Alt+T** opens these commands at the playback position. Use **Set loop start here**, then **Set loop end here**. **Play selected loop** starts at that range; **Clear loop markers** removes it. Setting markers alone does not seek. This is separate from whole-file Repeat and does not export a clip.

### Preferences and the mini player

Open **Preferences** from the gear in the top bar, **⋯ → Preferences**, or **Ctrl+,**. Preferences show the current settings alongside their names. Changes take effect immediately except for the decoder setting, which applies on the next launch.

- Music opens in the compact player by default, including files with embedded cover art. Playback controls, Repeat, seek and volume stay available. Queue and Preferences open separately, so music stays compact. Video returns to the normal size automatically. Turn off **Compact audio window** to keep the larger layout during music.
- Right-click the video, press the **Menu key**, or use **Shift+F10** for **Picture and LUT**, **Aspect ratio**, **Chapters**, **Bookmarks**, audio and subtitle controls. The timeline keeps its own menu. Turn off **Dark menus** for the Windows palette. Fio also respects high contrast.
- **More → Help and about** opens the Help center, Keyboard shortcuts, Playback Doctor and About. About shows this build's version, channel and bundled license information.

### Local media and playback options

- **Video, music and pictures:** Ctrl+O or drop on the window. The native **All files** filter lets you choose a renamed video or one without an extension; it still needs recognized media contents. Pictures stay open until you move on; Space, Page Down or the next button advances.
- **Playlists:** open a local M3U, M3U8 or PLS the same way. Fio keeps the list's order and skips missing, non-media and unsupported entries. Streaming HLS, external URLs and nested lists do not open. Fio's own `.fioqueue` also opens through Ctrl+O, or use **Open saved queue** in the queue window (Q). **Save queue** writes the ordered list to Fio Exports. A moved or unsupported item is skipped; if none remains, your current queue is kept.
- **Separate audio:** while a video is open, press **A → Add an audio file**. **A → Audio synchronization** shows the current offset and can move audio 50 ms earlier or later. These offsets reset on the next file. **A → Sound and volume** opens the larger volume control.
- **Picture orientation and old recordings:** **More → Playback options** has **Rotate picture clockwise**, **Reset picture rotation**, and **Deinterlace picture**. They affect playback only. Rotation is relative to the file's own orientation; the orientation and deinterlacing setting reset on the next file.
- **Keep watching:** the welcome screen shows **Continue at…** for the most recent eligible saved position and **Recent files** for the whole local list. A marked file's size and modified time must still match before Fio resumes it; otherwise it starts at the beginning. Files under 30 seconds and positions within five seconds of either end start at the beginning. Turn off **Resume from saved time** to keep recent files but always start at zero. A private session shows neither control.

### Network media and updates

Choose **More → Open network stream** or press **Ctrl+U**. Paste the direct HTTP(S) address for a media file, then press **Play stream**. The session won't save the address in its history. Use **More → Stop network stream** or **Retry stream** if the connection fails. Encrypted HTTPS is preferred. HLS, DASH, DRM sites and account sign-in URLs aren't supported.

**More → Playback options** groups audio, captions, rotation and playback settings. **S → Subtitle timing** shifts captions earlier or later; **S → Appearance: size, position and color** gives unstyled text subtitles six color choices and a Reset button. Authored ASS styles and bitmap subtitles keep their original colors. Open **More → Updates** to choose **Stable** (default) or **Nightly**. Choosing a track does not check, download, or change the installed app. An opted-in Nightly preference persists, except in private sessions. Stable and Nightly can be installed alongside each other. **Check for updates** reads release metadata for the selected track on the official GitHub repository. In an installed copy, choose **Download verified installer** and then **Install and close Fio** for an approved newer build. For a portable copy or an unverified release, choose **Open release on GitHub** instead. Private sessions never contact the update server. To skip the optional Desktop shortcut in the MSI, open its feature menu and mark **Desktop shortcut** as unavailable. The Start Menu entry stays installed.

### Sound, picture and shortcuts

The volume slider shows its percentage and goes directly from 0–150%. Past the 100% mark can be loud or clip. Fio never starts above 100% and does not adjust Windows volume. Press **V** for a larger slider and a mute-safe **Reset to 100%**. Choose **Aspect ratio** in the video menu to correct the displayed width-to-height ratio; choose **Original** to return to the file's ratio. Press **X** for **Matte framing**, which fits the whole unstretched picture into a different frame. Either control is viewing-only.

### Subtitle search, sleep timer and black bars

The Linux build also includes subtitle search, a sleep timer, black-bar crop, audio and caption timing offsets, and **Keep on top**. See the [Linux guide](docs/linux.md#everyday-playback) for its controls; the shortcuts and menu paths below are for Windows.

- **Ctrl+F** (or **S → Search subtitle lines…**) searches a local **SRT**, **WebVTT**, **ASS** or **SSA** file, or the selected text track in a local MKV (SubRip or ASS/SSA) or standard MP4/MOV (timed text). Type words to filter. Accents and case don't matter, and every word must appear.
- Press **Enter** or double-click a result to jump. A paused video stays paused. The timestamps reflect subtitle delay and speed. **Copy line** copies the selected dialogue without its timestamp. **Ctrl+C** does the same while the results list has focus.
- For picture captions, compressed or laced MKV subtitles, fragmented MP4 or complex edits, load an external subtitle file. Fio labels results from a different track and keeps searches on your computer.
- **Z** (or **Playback options → Sleep timer**) pauses Fio after 15 minutes to 2 hours, or when the current file ends instead of moving to the next one. A **Sleep** badge in the top bar shows the time left; click it or choose **Cancel sleep timer** to stop it. In fullscreen the badge appears during the final minute. The timer only pauses Fio and is not saved; Windows power settings are unchanged.
- **C** (or **Aspect ratio → Crop black bars…**) measures black bars in the current frame (pause on a bright scene for best results) and shows the picture area it would keep before anything changes. Choose **Apply crop** to fill more of the window with the picture, never stretched, and **Reset crop** to return to the full frame. Detecting again on another scene can only keep more picture. The crop is for the open file only, and resets on the next file. Snapshots and scopes use the cropped view. Rotated video and comparisons always show the full frame.

## Intros, bookmarks and scene markers

- With a clearly labeled, bounded intro chapter, Fio offers **Skip intro** while that part plays.
- When a chapter late in the file is named as end credits, Fio offers **Next episode** (or **Skip credits** if a scene follows). To do that without a click, turn on **Skip end credits automatically** under **Preferences → Advanced**. It is off by default.
- On Windows, **Preferences → Playback → Find intros automatically** is on by default. When you open a local episode named like `Show S01E09.mkv`, Fio can compare a short audio prefix with other episodes from the same season in that folder. It does not play or queue sibling files, modify them, upload audio, save fingerprints, or run in Private Mode. A suggestion appears under **Chapters (Ctrl+J) → Review suggested intro…**; Fio will not save a marker or jump without your action. You can turn automatic discovery off and still use the one-time **Find intro using episodes in this folder…** command or **Mark intro manually…**.
- **Ctrl+B** bookmarks the current time. Use **Ctrl+K** to jump or remove. On the timeline, **Bookmark this time** saves the selected timestamp, not just the playhead. Bookmarks are local and tied to the file; moving or replacing it can make earlier marks unavailable. Private mode does not read or save them.
- Right-click a local video and choose **Scene markers → Edit scene markers**. Set the start and end, name the scene, and choose **Warning**, **Intro**, or **Manual jump**. The **Start now** and **End now** buttons copy the current playback time.
- A manual jump shows a button that travels to a timestamp you choose. It never acts by itself, opens a site, runs code or opens any file. Warnings stay off until you choose **Warn and let me skip** or **Skip marked scenes automatically**. Unmarked scenes aren't inspected or filtered.
- **Add marker** or **Save changes** keeps edits for this exact video. **Export markers** writes a shareable JSON to your user folder’s **Fio Exports**, without your media path. Import applies a set to the current video for the session; saving an edit keeps the set. Private playback doesn't read or auto-save your markers, but you can still explicitly import and export.

A simple local marker file (times in seconds):

```json
{"version":1,"ranges":[{"kind":"warning","start":83.5,"end":96.1,"label":"Spiders"}]}
```

Use times from the exact cut you're watching. Use `kind: "intro"` for an intro range. Fio cannot turn a title-level age rating into scene markers.

Press **P** or choose **More → Picture and viewing look** for Cinema and video brightness. Original and Reset return to unadjusted video. The bundled Cinema LUT is included; importing custom LUT files is not supported yet. A known Rec.709 SDR movie with native gpu-next is required; HDR sources and comparisons stay Original. **F1** opens the keyboard reference. The tools are separate from the playback window, and Esc closes the active tool.

### Frame Lab

Press **L** for Frame Lab or **G** to go straight to its time field, even in fullscreen. Enter a time such as `01:02.500`. Comma steps backward and period steps forward. **Ctrl+S** saves the video frame.

Press **N** to start a note. Check **Note started at** above the field. Once you start typing, the draft keeps its time even if you seek or switch files and come back. Clear the text to start again at another frame. Choose **Add**, then **Export notes** for a Markdown copy. **More → Export all notes** saves a JSON report across files with filenames and no folder paths. Unsubmitted drafts are excluded.

**Compare two cuts:** open A, press B, choose a video for B. It opens paused and side by side. Press **Space** or **Play both** to play or pause both clips with A’s audio only. **W** toggles a full-size wipe. Drag the divider or use Shift+Left / Shift+Right to nudge it. Step A and check the B timestamp. B picks the frame covering the target, not necessarily the same frame number. Minus / plus move B by 10 ms; Shift+minus / Shift+plus move it by one frame. **End comparison** returns to A without stopping playback. Outside B's duration, that side goes dark instead of showing a stale frame.

### Storage

Frame and note exports go to `%USERPROFILE%\Fio Exports`. When closing Fio with unsaved notes, **Save all** writes a **Session notes** JSON file there, including drafts. Outside Private Mode, Fio also tries to save this recovery file when Windows ends your session.

When saving a generated SRT, choose its destination in the file dialog. Saved queues contain absolute paths, so check before sharing. Preferences and the 50 most recent file paths, plus up to 150 older ones with a resume point, live in `%LOCALAPPDATA%\FioPlayer\settings.json`. History can be turned off and cleared in Preferences. Run `FioPlayer.exe --private` to skip reading and saving preferences/history for that session. Explicit exports still write files.

### Try the included test pair from a source checkout

From the repository root, once the fixtures have been generated:

```powershell
.\dist\Fio-Preview\FioPlayer.exe --private --compare .\artifacts\fixtures\cfr-b.mp4 .\artifacts\fixtures\vfr-b.mp4
```

Step twice. At 80 ms the two pictures should be 2 and 1. Give B +40 ms and both should show 2. Neither the Windows release nor a standard source checkout contains the generated video files.

`--software` forces CPU decode for diagnosis. `--d3d11` selects a separate, experimental SDR surface. Leave both off for normal playback. See the repository for validation details and limits.
### Catching up with a live network stream

If a live stream falls behind after pausing or buffering, choose **Rejoin live** beside the Live badge (also in **More**). Fio reconnects to the same address and discards the old connection's local buffer. Playback may briefly pause while reconnecting, and any delay at the broadcaster remains. A deliberately paused stream stays paused; seekable network files keep their regular timeline.

### Live decode and bitrate (Windows preview)

Right-click the player and open **Live decode and bitrate**. Video and audio
rates are estimates from compressed input packets. Nominal and estimated
output FPS are separate, demux cache ahead is not decoder queue depth, and
decoder drops are separate from output drops. Missing values stay missing.
**Prefer GPU** requests compatible hardware decoding; the actual active
backend is shown independently and can remain CPU. **Use CPU** requests
software decoding for this session. Both switches are available for local
moving video. The selected preference does not issue the same decode request
again. Changing modes can briefly interrupt playback while libmpv restarts its
decoder and resumes from the current position. Defaults and automatic fallback
are unchanged. **Show overlay** keeps a small, non-interactive summary over
the video; sampling stops when the tool and overlay are both off or minimized.

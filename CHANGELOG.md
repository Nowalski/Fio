# Changelog

## Unreleased

## 0.1.21

- Open a video together with its subtitle file and the subtitles are added to it. Before, the subtitle was skipped.
- **Subtitle speed** is remembered per file, like subtitle and audio timing.
- Copying or saving a frame right after a seek waits for the new picture.
- Subtitle search reads long MKV films with TrueHD sound, MOV files, and tracks with a damaged byte or more than 60,000 lines.
- Playlists open files that VLC wrote with `%20` in the name, and files in a folder above the playlist (`../Music/song.mp3`).
- **Skip end credits automatically** (off by default) goes on to the next file when a chapter named as end credits starts, or to the scene after the credits. Windows: **Preferences › Advanced**. Linux and the macOS preview: the menu's **Settings** tab.
- The next episode of a season in the same folder starts with the audio and subtitle tracks you picked in the last one.
- When the queue moves on to a file that can't be played, Fio skips it and says so. After three in a row it stops.
- A file left with **Next episode** during its end credits starts from the beginning next time.
- Point at the clock to see when the file ends, such as "Ends at 22:41".
- Episodes stay in order when a folder mixes `S1E03` and `S01E02`.
- Preferred languages now include Danish, Norwegian, Finnish, Bulgarian, Greek, Hebrew, Indonesian, Vietnamese and Thai. Subtitle search reads the older Bulgarian, Greek, Hebrew and Thai encodings too.
- Windows: quick clicks on a button all count, such as **Next frame**, **B +10 ms** or **Mute**. So does a quick second press on the timeline or volume bar, and a quick second **[** or **]**.
- Windows: the download includes two short demo clips, so the welcome screen offers **Try the Frame Lab demo**.
- Windows: a file that fails while Fio is minimized from fullscreen no longer brings the window back up.
- Windows: the fullscreen bar stays while you use its buttons, and while the pointer rests on it during a pause.
- Windows: saved bookmarks show on the timeline as soon as a file opens, and jumping to one no longer waits for a sleeping drive.
- Windows: removing a file from the queue selects the next one, so **Delete** can be pressed again.
- Windows: **Alt+Enter** toggles fullscreen. Holding **Enter** or **Esc** a little too long acts once.
- Windows: closing a minimized window with unsaved notes brings it back to ask. **Ctrl** while dropping files adds them to the queue. The dialog for a comparison lists only videos.
- Linux and the macOS preview: when the queue moves on, the panel you are typing in stays open.
- Linux and the macOS preview: a video that follows music in a fullscreen or maximized window gets its own window size back.
- Linux and the macOS preview: **Cinema** and brightness work on videos without color tags.
- Linux and the macOS preview: replacing scene markers with imported ones keeps your **Warnings** choice for the next files.
- Linux and the macOS preview: save dialogs start in the video's folder with its name and time filled in, and accept names with dots.
- Linux and the macOS preview: a note takes the time it is written at when **N** was pressed earlier and left empty, and "Note added" stays readable.
- Linux and the macOS preview: a damaged bookmark or history file no longer stops resume and **Clear**. Preferences that can't be saved last for the whole session.
- Linux and the macOS preview: messages move aside for an open menu, the fullscreen bars hide again 10 seconds after **Tab**, and music with cover art shows its title and artist.
- Linux: files on FAT and exFAT USB drives keep their resume point, bookmarks and track choices after the drive is plugged in again.
- Every nightly now includes the corresponding source.
- Linux and the macOS preview: subtitles saved from speech can be read by other users, such as a media server.

## 0.1.20

- Search results show the time a subtitle appears after speed and delay adjustments. **Copy line** copies the selected dialogue. ASS and SSA searches keep dialogue mixed with drawings and group repeated layers.
- Saving a generated SRT preserves the previous file if writing fails. Cleanup skips active transcriptions and folders without Fio’s job marker.
- Windows Frame Lab shows when you started a note and keeps the draft at that frame while you seek or change files. A filtered queue can play the first match when the current item is hidden.
- On Linux and the macOS preview, edit or retime notes before exporting. Fio keeps recovery notes from different windows when they close together.

## 0.1.19

- Search the selected text track in local MKV and standard MP4/MOV videos with **Ctrl+F**. Use **Save generated subtitles as SRT…** to keep a Whisper transcript.
- Windows preserves deliberate playlist repeats. If M3U8 would lose a file, Fio suggests saving a Fio queue instead.
- Windows private playback ignores saved Whisper choices. **G** opens Go to time in fullscreen, and frame exports requested during an exact seek wait for the new picture.
- Linux and the macOS preview protect cleared history from older windows and preview scene imports with warnings off. **Replace** saves the preview. **Cancel** restores the original markers.
- Linux and the macOS preview keep note drafts with their original file and time. Wide windows show Queue and Frame Lab, fullscreen controls stay visible during keyboard navigation, and music with cover art opens in compact mode.

## 0.1.18

- Linux and macOS preview: holding or quickly tapping the arrow keys counts every press. Before, most presses were lost while a seek was still under way. The desktop's media controls add up the same way.
- Linux and macOS preview: logging out, shutting down or ending Fio from a terminal keeps the resume point and unexported review notes, as closing the window does.
- Linux and macOS preview: double-clicking a button, slider or empty bar no longer switches to fullscreen. Only the picture does.
- Linux and macOS preview: each video scope has its own title and space around it. Old plots clear when the next file can't be measured, very large windows say why, and **Esc** closes the scopes window.
- Linux and macOS preview: the Frame Lab bar has a row for B's name and timing, which was cut off at the normal window size. The tabs of the chapters and subtitles panels stay in place when you switch, and nothing looks selected before you use the keyboard.
- Linux and macOS preview: a paused or empty window wakes far less often, which helps on battery.
- Linux and macOS preview: a missing file in the queue is named, and the compact audio window opens up again to show it. The note about recovered review notes is no longer hidden by "Resumed at".
- Linux and macOS preview: files you open just as the current one ends are no longer dropped for the next queue item, **Ctrl+V** adds a copied subtitle file, and subtitle search says why a file has no lines.
- Linux and macOS preview: two windows on the same video no longer overwrite each other's scene markers.
- Windows: **Ctrl+V** opens a copied file, path or web address, and the mouse's back and forward buttons change file, as on Linux.
- Windows: **Space** keeps playing and pausing after you click a button and then press Shift, a volume key or another key that does nothing in Fio. Holding **F**, **M** or **Space** no longer switches back and forth.
- Windows: **[** and **]** change speed on German and other keyboards that type them with AltGr.
- Windows: searching Preferences finds **Clear recent files**, a search no longer stays on when the panel is too short to show its box, and **Enter** works on **Back**.
- Windows: the queue's Up next, Playback Doctor, Sound, Network, Crop and unsaved-notes panels use the same rounded boxes as Preferences, and four scene marker buttons lost their dark corners.
- Windows: opening a video after music in a maximized window brings back your own window size, a missing sound output is reported once, and **Next line now** says when there is no later line. The dialog for adding an audio track lists every supported format.
- Preferred languages now include Czech, Slovak, Hungarian, Romanian and Ukrainian. Subtitle search reads their older encodings too.
- A playlist saved from a queue of more than 5,000 files opens again. Subtitle search leaves out hidden comments in ASS files, and exported review notes name the film.
- Linux: Fio is offered under Open With for MXF, RealMedia and nine more formats.

## 0.1.17

- Linux and macOS preview: redesigned menus and panels. Settings sit in boxed groups with Fio's own icons, a one-line explanation and a clear switch, the toolbar uses the same icons, and the shortcut list is sorted into groups.
- Linux and macOS preview: the menu, the chapters panel and the subtitles panel are split into tabs, so a page fits the window instead of being one long list. **Ctrl+,** opens the Settings tab. The queue is no longer cut off in the compact audio window.
- Linux and macOS preview: **Wipe** in Frame Lab no longer closes the second video with "Could not open B".
- Linux and macOS preview: the queue is a real list. Click a file to play it, or the cross at its right to take it out.
- Linux and macOS preview: **About Fio** in the menu shows the version, the license and the open-source components.
- Windows: Help and About use the same boxed rows as Preferences, headings in all panels are plain text instead of spaced capitals, and the timeline's hover label has room for longer chapter names.
- **Add next files from this folder** in the queue adds the files that follow the playing one, such as the rest of a season.
- **Previous line now** and **Next line now** shift subtitle timing so that line shows at this moment. **Copy subtitle line** copies the text on screen.
- **Stereo mix** mixes surround sound down for two speakers. It is off until you turn it on.
- **Subtitle speed** fixes subtitles made for another frame rate, which drift further off as the film goes on. Linux: under **S**. Windows: Subtitles › Subtitle timing.
- **Copy current time** copies the exact position, such as `1:02:03.250`. It can be typed back into Go to time.
- Subtitle search reads styled ASS and SSA files too.
- The queue can be saved as an M3U8 playlist for other players (Linux: end the name with `.m3u8`).
- Linux and macOS preview: **Ctrl+V** opens a copied file, path or web address, and the mouse's back and forward buttons change file.
- macOS preview: open files from Finder with double-click, **Open With** or the Dock icon. ⌘C, ⌘V, ⌘X and ⌘A work in text fields, ⌘M minimizes, and ⌘W in the scopes window closes only that window. The app also carries the license texts of its Rust components.
- **ReplayGain** plays music with volume tags at an even level. It is off until you turn it on.
- Windows: copy or save a frame with its subtitles.
- Linux and macOS preview: mpv draws on its own thread, so opening a file or seeking no longer freezes the window for a moment.
- Linux and macOS preview: clicks and the wheel on a menu's empty parts no longer pause the video or change the volume. The mouse pointer hides in fullscreen, buttons show when they are pressed, and switched-off ones keep their shape.
- Linux and macOS preview: **Clear** in Recent files also forgets where each file stopped and its track choices, as on Windows. Bookmarks and markers stay.
- Linux and macOS preview: **Add next files from this folder** skips files that are already in the queue, the Frame Lab divider keeps its place after **Swap**, and exporting review notes no longer replaces an existing file without asking.
- Windows: the first file follows your preferred languages and sound output. Before, only the files after it were sure to.
- Windows: the Next and Previous media keys work while a file is still opening, **Pause video when Fio is minimized** also covers a video that starts while minimized, and skipping quickly no longer loses a file's saved tracks.
- Windows: an error from an earlier action no longer shows as the next file failing. Messages no longer stay in the title bar for good.
- Windows: Advanced and Scene markers show their last rows on short screens. Text boxes, sliders and switches have clearer edges, and screen readers name every text box.
- Windows: a downloaded update can be installed for a day instead of an hour, and a full disk or a replaced build is named as the reason. Fio is offered under Open with for saved queues and ten more formats.
- Playlists with Cyrillic, Japanese and other old-style names open on Windows, and subtitles from speech accept MP3, AAC, AIFF, AC-3 and WavPack files without tags.
- Linux and macOS preview: letter shortcuts work on Cyrillic, Greek and other non-Latin keyboard layouts, and number keys on AZERTY. **Space** presses the button you reached with **Tab**.
- Linux and macOS preview: the window follows fullscreen changes made by the desktop, media keys for play and pause no longer toggle, and saving the resume point on a slow disk no longer interrupts playback.
- Linux and macOS preview: the side bar of the file dialog is readable again on systems with a light theme.
- An A-B loop whose end was set while the video played now loops. Before, playback ran on past the end point.
- Stepping or seeking to the end while paused, and Frame Lab, no longer open the next file on Linux. The sleep timer waits for a file that is still opening.
- Windows: closing or restarting after a file failed to play keeps its place in the queue, media keys can move past such a file, the compact window's size is no longer saved as the normal one, and leaving fullscreen on a screen with another scale restores the right size.
- Windows: clearing recent files also stays cleared when a file was being opened at that moment, and canceling an update download removes the partial file.
- Subtitle search reads files in Central European, Cyrillic and Turkish encodings when that is your preferred subtitle language, and files with a few damaged characters.
- A first film sorts before its sequels: "Toy Story" comes before "Toy Story 2" when you open a folder.
- Checking for updates says so when GitHub limits requests from your network. On Linux a Nightly now offers the stable release of the same version.

## 0.1.16

- Windows: redesigned dark menus. Every command has an icon, a tick marks what is on, related commands sit together, the highlighted row is a rounded bar, and menus size themselves to their text. The right-click menu also closes its rows up on small screens instead of scrolling. High contrast and the light menus stay the ones Windows draws.
- Windows: redesigned Preferences and Advanced. Settings sit in boxed groups with an icon, a one-line explanation and a clear switch, the chosen language or sound output shows at the right, and **Clear recent files** moved into History and privacy.
- Linux and macOS preview: the menu is sorted into Playback, Picture, Sound, Tools, Preferences and Help, settings show a switch, and the black strip around menus in short windows is gone.
- Windows: panels no longer hide their lower controls in a small player (Advanced, Scene markers, Sound); a page that doesn't fit opens at full height instead. An open panel also follows the player into and out of fullscreen and the compact audio window.
- Windows: searching Preferences also finds the settings on the Advanced page, and **Esc** in the search box brings the full list back. The language and sound output menus open at the row you pressed, and the sound output row updates after a pick.
- Windows: **Skip intros automatically** skips once per file, so going back to the intro plays it.
- Windows: a video you or the sleep timer paused while Fio was minimized stays paused when the window comes back. **N** and **G** no longer type into a hidden field while scene marker edits are unsaved. Screen readers hear which tab or picture option is selected.
- Windows: bookmarks and scene markers are found again when a path is opened with different letter case, and on FAT drives after daylight saving changes. Ones already saved are still read.
- Linux and macOS preview: **Remove a file…** in the queue, and **Deinterlace** in the menu (for the playing file).
- Linux and macOS preview: a file with an intro at the very start resumes at its saved time with **Skip intros automatically** on, instead of jumping to the end of the intro and losing the saved time.
- Linux and macOS preview: with **Remember recent files** off, Fio no longer saves or uses resume points and track choices.
- Linux and macOS preview: two open Fio windows no longer drop each other's recent files, preferences or unexported review notes, and saved scene markers that can't be read are kept aside instead of being overwritten.
- Linux and macOS preview: **Add to queue** during a network stream lets the stream play on, and adding twice quickly keeps both selections. A missing sound output is reported when Fio starts with a file, can be switched back to the system default, and is used again when it returns.
- Linux and macOS preview: double-clicking the picture at the end of a file no longer starts it over, picking a subtitle track shows it after **H** hid subtitles, the speed list follows desktop media controls, leaving fullscreen after music restores the window size, and saving a frame, queue or markers adds the file extension when you leave it out.
- Windows and Linux: subtitles from speech use the audio track you are listening to (also a separate audio file), say so when no speech was found, accept WMV, FLV, MPEG, Ogg, FLAC and MP3 files, and quitting Fio stops whisper-cli and removes its temporary audio.
- Windows and Linux: subtitle search reads SRT files with doubled line ends, finds text after a blank line inside a caption, matches **İ** and accents stored separately, and treats `<b>W</b>ow` as one word.
- Windows and Linux: intro detection also reads episode names like `Show 1x02`.

## 0.1.15

- Windows: **Preferences › Advanced** collects the less common settings: skip intros automatically, timeline previews, pause video when Fio is minimized, longer arrow-key seeks (10 s), preferred audio and subtitle languages, the sound output and updates. Skipping intros and longer seeks are off until you turn them on. Back returns to Preferences.
- Linux and macOS preview: **Skip intros automatically** (once per file) and **Longer arrow-key seeks (10 s)** in the menu's preferences.
- Windows: panels (Preferences, Queue, Help, Picture and the rest) open inside the player's top-right corner instead of as a separate window with its own title bar. They stay above the play bar, move with the player, and can still be dragged aside (double-click the header to put one back). Every page has the same width.
- Windows: pages reached from another page (Preferences › Help › About › Licenses, About › Updates, Picture › Matte framing) have a **‹ Back** button in the header; the mouse back button, **Alt+←** and **Backspace** work too. Help and About entries are clear links, and About links to Updates.
- Windows: no button is highlighted when a panel opens; the keyboard focus ring appears once you press Tab or another key.
- Windows: Preferences has a search box (**Ctrl+F** in Preferences; Esc clears it), and Picture, Sound and Captions are tabs of one panel.
- Linux and macOS preview: **Play next automatically**, **Remember recent files** and **Resume from saved time** can be turned off in the menu, as in Windows Preferences. Turning recent files off clears the list. Screen readers announce Fio's messages.
- Windows and Linux: picking an audio or subtitle track in one file no longer carries its track number into the next file, so each file starts from your preferred languages.
- Windows: the Sound tool (**V**) shows the sound output and opens the list of outputs. A chosen output that comes back (plugged in, switched on) is used again, and switching back to the system default is saved.
- Windows: **Esc** in the scene marker editor asks before discarding unsaved edits, Ctrl+C and Ctrl+S say what to do when no video is open, screen readers name the queue, notes, shortcut, scene and subtitle lists, and settings saved while another Fio window is saving wait for it instead of failing.
- Linux and macOS preview: the Audio and subtitles panel opens before a file is playing, so preferred languages and the sound output can be set first. A copied frame stays on the clipboard after Fio quits, and an Audio list with audio turned off no longer shows the first track as chosen.
- macOS preview: shortcut labels use Mac keys (⌃⌘F, ⇧⌘, ? for shortcuts), and the first-launch steps describe macOS 15's Open Anyway button.
- Linux and macOS preview: **Recent files** at the top of the menu (with Clear), and **Continue at 12:34 · title** on the start screen for the newest file you didn't finish, as on Windows. A moved or deleted file leaves the list when you pick it. Private windows keep no list.
- Windows and Linux: Fio remembers the audio track, subtitle track (or subtitles off) and audio and subtitle timing you changed in each file, and puts them back the next time that file opens. Only what you changed is kept, so everything else keeps following your preferred languages.
- Windows and Linux: choose the **sound output** (speakers, headphones, HDMI) Fio plays through, in the Audio menu on Windows and the Audio and subtitles panel on Linux. If that output isn't connected at the next start, Fio says so and uses the system default.
- Windows and Linux: choose a **preferred audio language** and **preferred subtitle language** (Windows: Audio and Subtitles menus; Linux: Audio and subtitles panel). Fio picks those tracks first from the next file on, and remembers the choice.
- Windows: pressing ← or → several times quickly now adds up (three presses move 15 seconds), and arrow-key seeks while paused no longer decode the picture twice.
- Windows: the taskbar button shows playback progress (yellow while paused), and the Windows media flyout has a seek bar plus fast-forward and rewind (5 seconds), as Linux media widgets already did.
- Windows and Linux: **Ctrl+[** and **Ctrl+]** move subtitles 100 ms earlier or later and say the new delay. The subtitle timing menu items on Windows say it too.
- Windows: Recent files keeps resume points for up to 150 older files, so a long queue of short clips no longer pushes a half-watched film out of the list.
- Windows: Open export folder says so when it can't, and the whisper settings file is replaced safely.
- Linux: bookmarks, scene markers and resume points survive a network share being mounted again or USB drives changing order (the key no longer includes the device number; existing ones carry over). Saving the resume point no longer checks the file on disk every 30 seconds.
- Windows and Linux: a temporary file left by a crash no longer blocks saving scene markers or Linux preferences.
- Windows installer: Fio is listed under Settings › Apps › Default apps, so it can be made the default player; media files show Fio's icon, and more formats (VOB, MXF, RealMedia, APE, WavPack, AC-3, DTS and others) plus M3U and PLS playlists offer Fio under Open with.
- Debian package: software centres show Fio's name, summary and links (AppStream), the package lists its installed size, and `dpkg --verify` can check its files.
- Releases: a new Nightly is uploaded before the previous one is replaced, so a failed upload never leaves the Nightly track empty. The homepage is checked in a browser before each deploy, and the link update refuses to go back to an older version. Building from source now needs Rust 1.91, the version the Linux and Mac builds use.
- Windows: resume points kept beyond the 50 recent files are no longer dropped when Fio starts, the same film opened with a different letter case (`D:\Films` vs `d:\films`) keeps its resume point and one Recent row, and films on FAT32 USB sticks and SD cards still resume after the clocks change for daylight saving.
- Windows: the Recent submenu can no longer open the wrong file when the once-a-minute save lands while it is open, and a paused seek in an audio file with cover art no longer steps back a frame.
- Windows: screen readers now hear every message Fio shows (a polite live region), read queue and note rows by name, Tab moves through the buttons in the order they are drawn, and **F6** switches between the player and an open tool panel. Tooltips are dark and wrap.
- Windows: transport and right-hand buttons sit at one even 6-pixel gap, Repeat is the same size as its neighbours, and menu wording matches across menus and Linux ("Bookmark here", "Set loop end here", "Clear loop", "Close Fio", "More commands", "Clear recent files"). Check for updates stays available during a download so you can return to its progress. The shortcut list now names = for the comparison offset, Shift+F10 and F6.
- Linux: quitting with Frame Lab open no longer touches a freed window, a file dialog left open while the next episode starts no longer attaches its answer (markers, subtitles, notes) to the wrong file, exported notes are no longer reported as unexported at the next start, and earlier recovered notes are never overwritten.
- Linux: Frame Lab only offers B for a moving local video (not stills, cover art or streams), Alt+L and Alt+W no longer trigger Frame Lab, **I** says what it did when no video shows the readout, and a file lost mid-playback keeps its last position and stops B.
- Linux and macOS: touchpad scrolling changes volume and zoom in even steps instead of jumping to the limit, hover previews appear without waiting for the next refresh, and a failed HDR tone map says so.
- macOS preview: intro scan, whisper subtitles and episode detection now work (they read the Linux mount table before), Homebrew's whisper-cli is found, ⌘W closes, ⌃⌘F is fullscreen, ⌥M opens the menu, Cinema look files go to ~/Library/Caches, and the Mac app is built on pull requests that touch the GTK app.
- Windows and Linux: **Ctrl+C** (or **Copy video frame** in the menu) copies the picture on screen to the clipboard, ready to paste into a chat, document or image editor.
- Linux shortcuts now match Windows: **B** compares files in Frame Lab (bookmarks are **Ctrl+B**, as on Windows), **I** shows the live decode readout, and **Alt+M**, **Shift+F10**, the Menu key or **Ctrl+,** open the menu. Windows: **Ctrl+Q** closes Fio, as on Linux.
- macOS preview: now has every Linux tool: Frame Lab compare and notes, scene markers, intro scan, A-B loop, viewing look and brightness, scopes, timeline zoom, HDR inspector, live decode badge, compact audio window, dialogue boost, second subtitle, separate audio, whisper subtitles, hardware decoding and the update check. The display stays awake while a video plays (via macOS `caffeinate`), and Show file in folder selects the file in Finder. Still untested on a real Mac.

- Windows and Linux: **Shift+Page Up / Page Down** go to the previous or next chapter, and **1** to **9** jump to 10% to 90% of the file.
- Linux: fixed the queue's **Move up**, **Move down** and **Shuffle** buttons, which did nothing when clicked.
- Linux: closing Frame Lab's B (Close B, Swap, opening another file or quitting) could crash Fio. B's picture is now released before its player.
- Linux: a stream address that turns out to be a playlist no longer leaves Fio stuck on "Opening…".
- Linux: an Add to queue scan still running when the next file starts is no longer thrown away, Swap in Frame Lab no longer flashes a "Resumed at…" message, and "Sleep timer cancelled" now shows when a different file opens.
- Linux: review notes you didn't export are kept when you quit (in Fio's state folder), and Fio says where on the next start.
- Linux: the Audio and subtitles menu scrolls in short windows, **Z** opens the menu at the Sleep timer, Frame Lab's compare button is off until a video is playing, choosing a bookmark selects it (Go jumps), and the seek preview no longer leaves another time's frame up.
- Linux: "Next episode" on closing credits follows Next (it wraps with Repeat queue), the compact audio window grows back when a file fails, counts say "1 item", and screen readers hear the Repeat state.
- Windows: subtitles in a `Subs`, `Subtitles` or `Sub` folder next to the video are now really found (the folder list used the Linux separator).
- Windows: subtitle and audio timing menus are off when there is no subtitle or audio track to adjust, and changing Hardware decoding in Preferences says it applies on the next start.
- Playlists: lists with old Mac (CR-only) line ends load, a name starting with `;` in M3U is kept, a Windows list with `sub\file.mkv` works on Linux, a UTF-16 list with a stray final byte loads, and bad PLS entries are counted.
- Linux: **G** (go to time) accepts SRT-style times such as `00:01:05,250`.
- Linux and macOS preview: a private window never checks for updates, and the Mac preview offers its release page instead of a .deb.

- Windows and Linux: **Ctrl+←** and **Ctrl+→** jump to the previous or next subtitle line.
- Windows and Linux: **Show file in folder** (in the More menu on Windows, the menu on Linux) opens the playing file's folder with the file selected.
- Linux: hovering the seek bar names the time and chapter under the pointer, also for files without frame previews (HDR, audio).
- Linux: the keyboard shortcut list is a tidy two-column table that scrolls on small screens, Repeat queue has its own row, and the Repeat button sits apart from the playback buttons.
- Linux: fixed a crash when a playlist entry started with a non-ASCII character. A second Fio window gets its own media-controls name instead of none, the screen may sleep again while album art is shown for music, and the screen-awake request is retried if the desktop wasn't ready at login. The desktop's media widget can bring Fio to the front.
- Windows: a window saved on a bigger or second monitor now opens fitted to the screen it lands on, and a second Fio window opens offset instead of exactly on top.
- Windows: double-clicking at the end of a file no longer starts it again, frame step is off for still pictures, the Doctor drawer repaints a few times a second instead of on every update, decode stats aren't sampled while paused, and "Set loop start here" is off where there's no seek bar.

- Linux: desktop media widgets, media keys and Bluetooth headsets control Fio even when it's in the background (MPRIS). They show the file name, or "Private playback".
- Linux: **Repeat** in the queue starts again at the first file after the last one, and Next and Previous wrap around, as on Windows.
- Windows: Fio opens where you left it, at the same size, maximized or not, as long as that spot is still on a monitor.
- Windows: Fio now carries an application manifest. Paths longer than 260 characters work where Windows allows them (long paths turned on), and Windows' current common-controls library is loaded. Fio's own drawn controls look the same as before.
- Windows: the media flyout and lock-screen controls stay up while the next queued file opens, instead of closing and reopening on every track change.
- Windows installer: an update keeps a custom install folder, doesn't bring back a desktop shortcut you deleted, and offers **Open with Fio** for 27 media types instead of 8.
- Windows: a speed chosen while holding D stays after release, a file picked for whisper subtitles can't start on a different file after the queue moved on, and finished scans and update checks are no longer lost if they arrive while a browser or folder window is opening.
- Linux: the second subtitle no longer shows as the main one, so it can be turned off from its menu and subtitle search reads the right file.
- Linux: Frame Lab's B no longer freezes once it reaches its end, frame steps stay on whole frames at 23.976 fps, and Swap keeps the queue position and the swap point instead of jumping to a saved resume time.
- Linux: Add to queue after a file failed to play keeps the queue instead of replacing it, resume no longer plays a moment from the start first, and bookmarks stay visible on files with 100+ chapters.
- Playlists: VLC's `file://` entries and older ANSI-encoded M3U files now load, and on Linux and macOS a name with a colon ("Ep 1: Pilot.mkv") is accepted.
- Subtitles: a WebVTT file without a blank line after its header keeps its first cue, an unclosed `{\` no longer hides the rest of a line, and whisper.cpp progress keeps updating when its output has non-UTF-8 text.

- Windows: unsaved review notes and drafts are written to a recovery file (the same one **Save** in the exit prompt writes) when Windows restarts, shuts down or signs out, instead of being lost.
- Windows: the mouse wheel changes the volume on precision touchpads and smooth-scrolling mice. Small scroll steps used to round away to nothing.
- Windows: in-app update downloads allow time for slower connections (about 1 Mbit/s for the whole installer) instead of failing after 90 seconds, and update checks use the system proxy.
- Windows: opening a menu no longer re-checks the playing file on disk each time for its bookmarks, which could freeze the window while a sleeping network drive woke up.
- Linux: the screen no longer blanks or locks while a video plays. Fio asks the desktop over D-Bus and lets go when you pause or the video ends.
- Linux: changing the volume unmutes, going past 100% warns once, and a launch never starts above 100%, as on Windows.
- Linux: **A** opens audio and subtitles and **Ctrl+J** chapters, as on Windows; shortcut help now lists them and **R** (repeat this file). The seek and volume tracks have more contrast.
- Windows and Linux: subtitles named like the video are also found in a `Subs`, `Subtitles` or `Sub` folder next to it.

- Linux: portrait HDR phone videos (HLG or PQ with a rotation tag) are no longer squashed to landscape when Fio draws in software. The tone map now runs before the turn.
- Linux: Detect and Apply crop works for 4K HDR files on the software path. Before, mpv ignored the crop because the tone map had already scaled the picture to 1080p, while Fio said it was applied.
- Linux: files whose names aren't valid UTF-8 are now counted in the "skipped" message instead of vanishing from the queue without a word.
- Linux: the Skip button no longer rebuilds itself every 90 ms, and the whisper button no longer keeps the main loop busy while subtitles are made.
- Linux: the next file no longer starts with the previous file's Rotate, Cinema look or brightness for its first frames, and a "Next episode" button can't carry over to a picture or stream.
- Linux: changing speed while holding D keeps the new speed when D is released.
- macOS preview: tools that aren't in the Mac build yet (Frame Lab compare, notes, scene markers, A-B loop, viewing look, intro scan, second subtitle, separate audio, whisper subtitles and a few toggles) are hidden instead of shown as dead buttons. Two of them used to replace the queue with the chosen file. ⌘+wheel now zooms the picture as the help says, and the start screen says it's the Mac preview.

## 0.1.14

- macOS: the Apple Silicon download is now a self-contained app (`Fio-VERSION-macOS-arm64.zip`) that needs no Homebrew. It bundles GTK, mpv and FFmpeg, whose sources are attached as `Fio-VERSION-macOS-arm64-Runtime-Source.zip`. It is still not notarized: Control-click and choose Open the first time.
## 0.1.13

- macOS: releases and nightlies now include an untested preview for Apple Silicon Macs (`Fio-VERSION-macOS-arm64-Preview.zip`). It is not signed or notarized and needs Homebrew's GTK and mpv; see *Read me first.txt* in the zip.
- Linux: a file that can't be played now names the file and the likely reason (for example "Format unrecognized. Check that the file downloaded completely."), using the same hints as Windows.
- Linux: long messages wrap onto up to three lines and stay a little longer, instead of being cut off after about 56 characters.
- Linux: if the system's FFmpeg can't tone map (no `zscale`), Fio now tries once per file and keeps the original picture, instead of rebuilding mpv's video filters on every tick.
- Linux: HDR10 and HLG movies no longer look blown out. Linux draws video in software by default, and there mpv clipped HDR to SDR, washing highlights to white and shifting bright colors. Fio now tone maps them with FFmpeg's Hable curve (at up to 1080p, then scaled to the window), also for Frame Lab's B. This uses noticeably more CPU for HDR files only.
- Linux: when Fio draws video in software (no OpenGL, and always for Frame Lab's B), a phone video with a rotation tag or the Rotate button no longer closes the app with an mpv assertion. The picture is turned with FFmpeg's transpose filter instead; with OpenGL mpv still turns it.
- Linux: Rotate and Reset also fit a zoomed picture again, since a zoomed spot does not survive a quarter turn.
- Linux: opening Frame Lab on a zoomed picture fits it again first, so A and B are compared at the same framing.
- Linux: screen readers now hear a name for the 33 icon-only buttons, sliders and lists (taken from their tooltips); before, GTK announced them without one.
- Linux: click the clock to switch between time played and time left, like the Windows fullscreen clock. The clock keeps its width so the seek bar does not jump.
- Linux: G opens a Go to time box (h:mm:ss, m:ss or seconds), and Ctrl+Shift+O (folder), Ctrl+L (add to queue), Ctrl+S (save frame), Ctrl+B (bookmark) and Ctrl+K (bookmarks) work as on Windows.

## 0.1.12

- Linux: dropping a subtitle file on a playing video adds it, as on Windows, instead of trying to replace the queue. An added subtitle is shown even after H hid subtitles.
- Linux: files dragged from a network share in the file manager (smb://, sftp:// and other GVFS mounts) now open through their mounted path instead of being ignored.
- Linux: the Windows shortcuts [ and ] (speed down and up), Page Up and Page Down (previous and next file) and / (shortcut help) now work too.
- Linux: Shift+Left/Right seek 30 seconds, as on Windows (Page Up/Down change file). On both systems [ and ] show the new speed, also at the 0.25× and 4× ends.
- Linux: playback speed now carries over to the next file instead of snapping back to 1×, and the speed menu offers the same 0.25× to 4× steps as Windows.
- Linux: volume and caption size are remembered between launches, as on Windows (not in Private mode).
- Linux: a second subtitle track and subtitles hidden with H no longer carry over to the next file, where the same track number could be a different language. Windows already reset both.
- Linux: Ctrl+wheel zooms the picture around the pointer, a drag moves the zoomed picture and 0 fits it again, as on Windows. In Frame Lab, 0 still resets the comparison.
- Linux: a click on the picture plays or pauses and a middle-click on the seek bar shows the whole file again, as on Windows.

## 0.1.11

- Security: serde_json 1.0.157 and serde 1.0.230. Fixes RUSTSEC-2026-0650 (deeply nested JSON, such as a hostile update or release answer, could overflow the stack), RUSTSEC-2026-0649 and RUSTSEC-2026-0659, and replaces the yanked serde 1.0.229.
- Linux: Fio is offered under Open With for more of the formats it plays (FLV, WMV/ASF, 3GP, Ogg Theora, AAC, Opus, Vorbis, Matroska and WebM audio, AIFF, WMA, APE, WavPack, AC-3, DTS, AMR, and M3U8 playlists).

## 0.1.10

- Windows: shutting down, restarting or signing out with Fio open now keeps the resume time and preferences (Windows can end the app without closing it). While playing, they are also saved every minute, so a crash or power cut resumes near the right place.
- Windows: switching to another app while holding D no longer leaves playback stuck at 2×.
- Linux: the resume time is also saved every 30 seconds while playing, so a crash, a killed session or a power cut continues near where you were, not where the file was opened.
- Linux: messages on the start screen and the audio card are visible again. A file that couldn't play, skipped queue entries or an update check started there used to show nothing.
- Linux: opening a folder sorts it like Windows: numbers in natural order ("Episode 2" before "Episode 10") and pictures after videos.
- Linux: clips shorter than a second get a full-length seek bar, and the HDR inspector no longer checks the file on disk several times a second (slow on network drives).
- Linux: a zoomed timeline says "playhead outside" when playback leaves the visible range, as on Windows, and the compact audio window keeps its size across fullscreen.
- Linux: Check for updates in the playback menu asks GitHub for the latest stable release (through the system's libcurl, only when clicked) and offers its .deb to install with apt. Fio never installs packages itself.
- README and homepage: Linux now lists the same viewing and review tools as Windows.
- Linux: JPEG XL stills are listed as supported; Debian 13's FFmpeg decodes them through libjxl.
- Linux: compact audio window. While an audio-only file plays, the window shrinks to a small now-playing player and returns to its size when video plays, as on Windows (unless maximized or fullscreen). Turn it off in the playback menu. The now-playing card also shows tagged titles and albums.
- Linux: HDR inspector. In the scopes window, Measure source nits reads a paused BT.2020 PQ frame before tone mapping (min, linear average and peak nits) and switches the waveform and histogram to source PQ, using the Windows probe.
- Linux: Live decode readout in the playback menu: active decoder, bitrates, frame rates, cache and dropped frames over the video, as on Windows.
- Linux: timeline zoom. The mouse wheel over the seek bar zooms around the pointer (up to 256×, never below a quarter second), Shift+wheel pans, and Ctrl+0 shows the whole file. The end label shows the visible range. Same zoom steps as Windows.
- Linux: the Cinema look and brightness trim for local Rec.709 SDR movies, under Viewing look in the playback menu, as on Windows. HDR files, streams and Frame Lab keep original colors.
- Releases: each **Build release** run also publishes a signed Nightly (installs beside Stable as Fio Player Nightly) for the in-app Nightly update track.

## 0.1.9 - Linux catches up: Frame Lab, scopes, notes, Whisper subtitles and more

- Linux: timeline previews. Rest the pointer on the seek bar to see the frame at that time, for local SDR video, as on Windows.
- Linux: H hides or shows subtitles, and the queue can be searched, reordered (Move up / Move down for the playing file) and shuffled after the current file.
- README, homepage and Linux guide now list what Linux has gained since 0.1.8.
- Linux catches up with more Windows playback features: it resumes local files where you stopped (Home starts over), has an A-B loop in the playback menu, can show a second text subtitle at the top, and can add a separate audio file next to the audio track list.
- Linux: timecoded review notes, as on Windows. Press N (or Note in the Frame Lab bar) to note the current frame, jump back to any note, and export the file's notes as Markdown from the bookmarks menu.
- Generate subtitles from speech with your own whisper.cpp, on Windows and Linux. Fio decodes the audio to a private temporary file, runs the whisper-cli program and model you choose, and loads the result as a "Whisper (local)" track. Nothing is uploaded, Fio ships no speech model, and the temporary files are deleted afterwards. Find it in the Subtitles menu.
- Credits skip on Windows and Linux: when a file's chapters name the end credits, Fio offers Next episode (or Skip credits when a scene follows them). Nothing skips by itself, and on Windows the button can be dismissed.
- Dialogue boost on Windows and Linux: lifts voices and evens out loud and quiet scenes, using FFmpeg's built-in audio filters. Find it in Sound and volume (V) on Windows and in the playback menu under Audio offset on Linux. Off by default and remembered outside private windows.
- Hold D to play at 2× until you let go, on Windows and Linux. Your own speed comes back on release, including when focus moves to another window.
- Linux: the software renderer no longer blocks the window while waiting for each frame's display time. Frames are painted on a timer, so the UI stays responsive during playback. `--bench SECONDS` prints playback timing for one file (see bench/LINUX_BENCH.md).
- Linux: scene markers. Mark warning scenes, save an accepted intro for next time, choose whether warnings ask or skip, and import or export the same JSON as Windows.
- Linux: opt-in hardware decoding in the playback menu, with software decoding as the fallback. The playback menu now scrolls in short windows instead of cutting off its last items.
- Linux: Frame Lab (L). Open a second video as B beside the playing one, side by side or as a wipe with a movable divider (W). B follows A, holds the exact frame while paused, and can be shifted by a frame or 10 ms. Swap A and B, or close B and keep playing.
- Linux: video scopes (Ctrl+I) with the RGB parade, waveform, vectorscope and histogram.
- Linux: intro detection under Chapters. Find an intro from nearby episodes or use the current chapter; Skip intro appears only after you accept the range.
- Windows: explicit intro scans and Frame Lab drops now work on mapped network drives, and the current chapter can be used as the intro draft.
- Intro scans now listen to the first 10 minutes of each episode (was 4), so title sequences after a long cold open are found instead of a clip repeated in "previously on" recaps. Scans may take longer on network drives.
- Windows: timeline thumbnails now show for files on mapped network drives.
- Frame Lab: tidier Linux control bar, Shift+arrows move the wipe divider, B goes dark outside its own length on Linux, and Shift+minus / Shift+plus move B by one frame on both platforms.
- Windows: Skip intro, the sleep badge and the HUD have cleaner rounded corners over video.

## 0.1.8 - subtitle search, sleep timer and black-bar crop

- Search the lines of a local SRT or WebVTT subtitle file with Ctrl+F and play from any line. Embedded, ASS/SSA and picture subtitles are labeled as unsupported.
- Sleep timer (Z): pause after a set time or when the current file ends. A visible badge cancels it. It only pauses Fio.
- Crop black bars (C): review the measured picture area, then apply a crop for the open file; Reset restores the full frame. Unrotated video only.
- Reopening a recent file no longer checks it on the window's thread, so an unreachable drive can't freeze the player. A changed file still starts at the beginning.
- Fixes: a damaged settings file no longer blocks saving; failed exports leave no partial file; one failed playback option no longer stops the engine; notices now appear in fullscreen and the mini player; Space after clicking a button plays or pauses; auto-advance no longer takes focus from a text field.
- Saving a frame no longer pauses playback updates while the PNG is written; video scopes and labels allocate less while running.
- Debian: subtitle search, the sleep timer, black-bar crop, subtitle and audio timing offsets, and Keep on top. Subtitles added after a file opens now appear in the menu, and bookmark selection is kept when the list refreshes. Frame Lab, scopes, scene markers, intro suggestions and in-app updates remain Windows-only.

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

# Local intro suggestions (experimental on Windows)

Open a regular local video with a filename such as **Show Name S01E09.mkv**. Open **Chapters (Ctrl+J) → Find intro using episodes in this folder**. This is an explicit, one-time scan; it does not happen on open. Fio accepts ordinary case and separators, including `Show.Name.S01_E09.1080p.mkv` and `Show Name S01 E09 - 10 Days.mp4`, and the older `Show Name 1x09.mkv` style. It checks only the containing folder on a local fixed drive: at most 2,048 directory entries and four nearby eligible siblings of the same show and season. At least three distinct episodes are required. It skips offline/recall placeholders, hard-linked duplicates, ambiguous versions and multi-episode names, and never searches subfolders, mapped drives, network shares, or symlink/junction paths.

Video playback, the queue, history, and other windows are left alone. Only a bounded opening section of each available episode's default audio track is decoded in the background. No network, audio playback, temporary PCM files, or saved audio fingerprints are involved. Work has a 30-second cooperative budget across discovery, decoding and matching (an operation waiting in the OS may take longer to unwind). Switching the playing clip cancels and invalidates the scan, even if you immediately go back; Chapters can also cancel it. Only one scan can run at a time. Private playback does not offer scanning.

If Fio finds one convincing repeated sequence, open **Review suggested intro** in Chapters. The edit form contains an unsaved, approximate range. Preview or correct it, then choose **Add marker** if it is really an intro. Nothing is automatically saved or skipped. A single different opening can be excluded if at least three episodes, including the one playing, support one convincing range. Conflicting ranges are not offered. A recurring recap, song, or logo could still match; differing audio tracks or altered intros can produce no result. The scanner does not infer a range from end credits. **Mark intro manually** remains available when no match is found. An authored Intro overrides any automatically offered embedded Intro.

The scan has not been implemented in the Linux or macOS controls. Existing embedded chapters and manual markers are separate features.

## Embedded chapters and Plex are separate

Fio can offer **Skip intro** for a clearly named, early embedded chapter only when it has a real following chapter and the decoded chapter table has no missing or duplicate boundaries. End Credits alone never implies an intro. An incomplete table can still be usable in the Chapters list even when it cannot safely supply an intro. This policy is shared between the Windows and GTK playback shells.

[Plex Media Server generates its own markers by comparing audio across episodes](https://support.plex.tv/articles/skip-content/). A Skip Intro button in Plex does not show that the intro is embedded in the same video file. Fio does not connect to a Plex server, fetch markers, open private Plex media, or accept Plex credentials.

For timestamps you already have permission to use, choose **Chapters → Mark intro manually** or **Chapters → Import Fio scene markers** in Windows. JSON is an inert, versioned Fio format, not a Plex export connector. For example:

    {"version":2,"ranges":[{"kind":"intro","start":14.2,"end":39.7,"label":"Intro"}]}

Times are seconds within the currently open file. Import is session-only unless you save a marker through the editor. An imported or authored intro takes precedence over the embedded suggestion, but never makes Fio skip without a click. No URL or external command is allowed in an intro range.

## Reproduce with original synthetic episodes

On a Windows development machine with the matching app-local libmpv and runtime beside the test executable, generate corpus folders with:

    python bench/intro-episodes-qa.py <path-to-ffmpeg.exe> <scratch-folder>

Set FIO_INTRO_QA_ROOT to that scratch folder, then run the ignored Rust test filter actual_runtime_finds_a_preview_only_intro_and_rejects_unrelated_episode_audio in the test executable. It tests real local file discovery and AAC/Opus decode, a conservative positive/negative match, and cancellation. Separately, run the chapter fixture harness:

    python bench/intro-chapters-qa.py <runtime-folder> <ffmpeg-path> <scratch-folder>

Neither script uses real media.
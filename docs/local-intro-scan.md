# Local intro suggestions

Open an episode such as **Show Name S01E09.mkv** in a folder containing at least three episodes from the same season. Fio recognizes common separators and names such as `Show.Name.S01_E09.1080p.mkv` and `Show Name 1x09.mkv`. It considers up to 2,048 entries in this folder and compares the current episode with up to four nearby episodes. It skips ambiguous versions and multi-episode names.

| Player | Start a scan | Keep a suggestion |
| --- | --- | --- |
| Windows | **Preferences → Playback → Find intros automatically** is on by default for eligible local episodes. For a one-time scan use **Ctrl+J → Find intro using episodes in this folder**. | Open **Review suggested intro** in Chapters. Check the times, adjust them if needed and choose **Add marker**. |
| Linux and macOS preview | Open **Chapters → Find intro using episodes in this folder**. Scanning starts only when requested. | Review the range, then choose **Use as intro** to save an Intro marker for this file. |

Automatic discovery on Windows is limited to fixed local drives. A manual scan can read eligible files from a mapped drive, which may generate network traffic. Fio decodes part of the default audio track of each episode in the background. It does not add the other episodes to your queue, upload the audio or save fingerprints. Private playback disables scanning. Switching files cancels the scan.

Check the suggestion before accepting it. A repeated recap, song or logo can match, while dubbed or altered openings can give no result. At least three distinct episodes including the one playing must support a single range. An unaccepted suggestion never triggers a skip. Automatic skipping is a separate preference.

## Embedded chapters and Plex are separate

Fio can offer **Skip intro** for a clearly named, early embedded chapter only when it has a real following chapter and the decoded chapter table has no missing or duplicate boundaries. End Credits alone never implies an intro. An incomplete table can still be usable in the Chapters list even when it cannot safely supply an intro. This policy is shared between the Windows and GTK playback shells.

[Plex Media Server generates its own markers by comparing audio across episodes](https://support.plex.tv/articles/skip-content/). A Skip Intro button in Plex does not show that the intro is embedded in the same video file. Fio does not connect to a Plex server, fetch markers, open private Plex media, or accept Plex credentials.

For timestamps you already have permission to use, choose **Chapters → Mark intro manually** or **Chapters → Import Fio scene markers** in Windows. JSON is an inert, versioned Fio format, not a Plex export connector. For example:

    {"version":2,"ranges":[{"kind":"intro","start":14.2,"end":39.7,"label":"Intro"}]}

Times are seconds within the currently open file. An imported or authored intro takes precedence over an embedded suggestion. See [Viewing markers](viewing-markers.md) for the import, preview and save controls on each platform. An intro range cannot contain a URL or external command.

## Reproduce with original synthetic episodes

On a Windows development machine with the matching app-local libmpv and runtime beside the test executable, generate corpus folders with:

    python bench/intro-episodes-qa.py <path-to-ffmpeg.exe> <scratch-folder>

Set FIO_INTRO_QA_ROOT to that scratch folder, then run the ignored Rust test filter actual_runtime_finds_a_preview_only_intro_and_rejects_unrelated_episode_audio in the test executable. It tests real local file discovery and AAC/Opus decode, a conservative positive/negative match, and cancellation. Separately, run the chapter fixture harness:

    python bench/intro-chapters-qa.py <runtime-folder> <ffmpeg-path> <scratch-folder>

Neither script uses real media.

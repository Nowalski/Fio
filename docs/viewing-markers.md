# Fio viewing markers

Fio can show a small in-video **Skip intro** action for a usable embedded opening chapter. In an unmarked video, this is not scene recognition. A viewer can explicitly import authored ranges from a local JSON file. The file is never sent elsewhere and never changes the video.

## Author a marker file

Name it something like `Episode 4.fio-scenes.json`. Include start/end seconds from the **same cut** of the video. A skipped range ends just after its marked end to avoid landing on the last marked frame when the source has fractional timings.

```json
{
  "version": 1,
  "ranges": [
    { "kind": "intro", "start": 14.0, "end": 47.5, "label": "Opening credits" },
    { "kind": "warning", "start": 83.5, "end": 96.1, "label": "Spiders" }
  ]
}
```

Use **right-click video → Scene markers → Import local scene markers**. Then choose **Warn and let me skip**, **Skip marked scenes automatically**, or **Warnings off**. Importing a file does not enable warnings by itself. Marker imports and modes apply only to this local playback session. No auto-detection, upload, download or subscription is involved.

- Each range needs a label and a valid start/end within the video. Up to 128 ranges and 96 KiB are accepted. Combine overlapping or immediately adjacent warnings. A final end must leave a small playable tail; warnings are not used to skip the final frames of a file.
- A mismatched cut, unmarked content, seek behavior, or transition may still expose unexpected images or sound. Do not treat this as safety or parental-control software. A title-level age rating like FSK 18 does not tell Fio where any scene starts or ends.
- The standalone Windows tool saves bookmarks in the user's app data, with a key derived from the local filename path/identity. Bookmarks for different files with the same name are separate. No path is written to individual bookmark files or exported.

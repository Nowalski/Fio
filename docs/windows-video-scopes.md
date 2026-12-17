# Windows: Video scopes and HDR inspector

Open a single local movie with the standard renderer. Right-click the picture and choose **Video scopes + HDR inspector**, or press **Ctrl+I**. The tool is also available from **More → Review and snapshots**. Opening it does not pause the movie. **Esc** closes the focused tool.

- **Quad** shows all four plots. **Parade**, **Wave**, **Vector** and **RGB** expand one plot at a time. Tab and Enter work on the view buttons.
- Hover over the actual picture, not the player controls or black bars, for a swatch, 8-bit RGB, hex code, weighted luma and output coordinates. These are positions in the rendered picture, not the original pixel grid. Pause for a stable sample.
- The RGB parade separates channels. The waveform shows Rec.709-weighted code luma versus horizontal position. The vectorscope plots corresponding Cb and Cr. The RGB histogram uses logarithmic density. The plots, average and peak use a regular grid of up to 256 × 144 points, so they can miss very small highlights. The pointer reads the exact pixel from the captured picture. Fio retains those picture pixels, not the excluded margins.
- The source line shows transfer (including PQ or HLG when reported), primaries and decoded format. MaxCLL, MaxFALL and mastering peak are optional stream descriptors reported by libmpv, in cd/m². Missing tags are not estimated.

**What the scopes measure:** The plots and pointer use libmpv's in-memory 8-bit picture render. Scaling, tone mapping, viewing looks and burned-in material affect those values. Player controls and separately rendered captions are excluded. These values are not a source HDR waveform, source nits, or a measurement of monitor brightness. The displayed time is playback position at capture, not an exact source frame timestamp. Use **Measure paused frame** for the separate [source PQ measurement](windows-pq-source.md) when available.

## Fullscreen and cost

Scopes continue updating while playing in fullscreen, including on an ultrawide display. If the fullscreen player moves to another display, Fio fits that display and gets a fresh sample, without moving a detached Scopes window or losing the saved windowed size. Exiting fullscreen resumes scopes at the restored picture size.

The tool reads no desktop pixels and saves no image files. Live plot refresh slows down for larger or more expensive renders; it is not meant to redraw every movie frame. Only one snapshot can be outstanding. Cursor moves read the last available picture without asking for another snapshot. Pause holds a valid sample; hiding the tool suspends updates. Outputs over nine million pixels are intentionally unsupported. Minimize, active seeking, comparison, warning ranges and scene changes suspend sampling or clear the frame. Streams, stills, audio-only files and the experimental owned renderer are not supported.

## Rechecking

Run the Rust tests with the Windows toolchain. Then open a generated split-color clip and verify the swatch, letterbox rejection, active pattern changes and close. While playing, keep Scopes open and move the fullscreen player between different-size monitors, exit fullscreen and re-enter. Confirm bounds, advancing plots and matching cursor placement. On a tagged PQ fixture, compare the transfer, primaries and authored light-level metadata with the source tags, not the scope's 8-bit peak. Compare live, hidden and closed cost on the same clip and monitor, record compositor marker observations separately from mpv output-drop counts, and repeat in balanced order.

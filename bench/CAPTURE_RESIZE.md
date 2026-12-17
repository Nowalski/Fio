# Windows optical observer resize regression

`measure_fio.exe` is a developer-only Windows Graphics Capture observer, not a file in the player distribution. The Round 7 native receipt initially had no valid markers after enlarging the player during a single watch; an attempted subsequent capture on that observer reported `0x887A0005` (the capture GPU device was removed). The exact player itself kept playing. The initial harness workaround recreated the watcher around resize, which hid the failure inside the observer rather than fixing it.

Windows may report the new frame content dimensions while the frame pool still supplies its older D3D texture. Checking the announced dimensions alone allowed a source scanline outside the actual texture. [Windows Graphics Capture's frame processing guidance](https://learn.microsoft.com/windows/uwp/audio-video-camera/screen-capture) distinguishes the backing surface from reported content, and [D3D11 CopySubresourceRegion](https://learn.microsoft.com/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-copysubresourceregion) requires the source box to fit in that actual resource.

The observer releases the size-changing frame before recreating its pool; it doesn't sample that old-geometry frame. Subsequent copies are bounded against the reported content, actual source texture, and staging-row width. An actual GPU read failure is no longer quietly discarded as a missing barcode. The existing launch/seek and peer barcode formats, optical marker rules, and timing source remain unchanged. No product code, decoder, runtime DLL or image settings changed.

## Reproduce on Windows

```text
cargo build --release --locked --example measure_fio
python -B bench/capture_resize_windows.py --app <exact FioPlayer.exe> --observer target/release/examples/measure_fio.exe --video <generated 60-fps Fio latency clip> --token <clip token> --trials 12 --output <private receipt.json>
```

Use a generated 12-second 60-fps clip with the `bench/latency_fixtures.py` pixel marker layout. The smoke verifies the legacy exact 5-second seek at frame 300, so do not substitute a different frame rate. The optional `--peer-video` uses the separate peer CRC barcode and defaults to token one; it tests the Fio target in the peer observer, not other players. The test uses a disposable settings location, its own windows, and targeted commands. It observes the actual pool-size event in `watch-resize PID` and advancing numbered pixels after each checked Win32 geometry change, without a sleep/retry workaround in the test or tearing down the observer between resizes.

Same app, same observer process through all 12 candidate app sessions, 72 size changes and all 12 minimize/restore sequences. Legacy `watch PID` still starts on frame 0 and settles a paused +5-second seek at frame 300. The Fio path in `watch-peer` still reads the original encoded peer fixture. This verifies observer recovery and picture correctness at the sampled stages. It does not benchmark player speed, mixed-DPI monitor moves, cable unplugging, or recovery after an unrelated driver reset.


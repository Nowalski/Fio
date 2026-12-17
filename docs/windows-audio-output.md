# Windows audio output recovery

Open **More → Sound and volume** or press V. The **Audio signal** rows separate the decoded source layout from the audio stream negotiated by the current output driver. The Windows driver name does not identify a physical endpoint, channel count at the speakers, hardware mode, or display path. Diagnostics export layouts, rates and driver name but not device names, IDs, or other private audio data.

**Reconnect audio output** reopens the active output using pinned libmpv’s internal `ao-reload` command ([source](https://github.com/mpv-player/mpv/blob/v0.42.0/player/command.c#L6637-L6642)). It does not use the similarly named command that reloads an external audio track. An exact real-WASAPI, muted test found the libmpv output reset alone advanced paused 5.1 audio-only playback by ~231 ms at a 2.5-second position. Fio issues an exact seek back only for a paused, seekable local audio-only item (including cover art). It does not force a video seek, resume a paused item, select an audio track, change Fio mute/volume or the Windows endpoint/default. The existing libmpv hotplug behavior remains in charge of automatic device notifications. No new poller runs during normal playback.

The control is unavailable in Frame Lab comparison, while loading/seeking, after EOF, and if no active output or selected track is known. It cannot promise recovery when the driver has disappeared or failed before it had a usable audio stream. The engine confirms a real output reconfiguration rather than promising success from the command return alone. A future runtime without the internal command reports failure instead of reloading the media. Audio mute is session-local; reconnecting is not restarting the player.

## Repeat the focused native cases

Use the previous and candidate Windows portable folders, the current developer-only WGC observer, and generated audio-only and numbered A/V media. The numbered fixture with token one contains six-channel PCM and a second independent mono PCM track.

```text
python -B bench/audio_reconnect_windows.py --candidate <FioPlayer.exe> --baseline <prior FioPlayer.exe> --video <numbered A/V fixture> --audio <six-channel synthetic WAV> --observer <measure_fio.exe> --token 1 --trials 3 --output <receipt.json>
```

The harness launches muted private sessions and reads actual WASAPI output properties, preserves local-only synthetic profiles, and uses compositor frame markers for the picture. It does not touch the system’s master audio or physically sleep, unplug, or change its default output. Engine A/V sync residual is not speaker/display latency. A separate isolated Debian PulseAudio test can measure rendered PCM against displayed synthetic frame markers, but is not evidence of a physical hardware change or Windows sleep recovery.


# Fio third-party notices

The Fio application is available under GPL-3.0-or-later. [LICENSE](LICENSE) contains the GPL version 3 terms. This source preview does not redistribute a Windows playback DLL or installer.

## Playback runtime

Fio uses the [mpv client API](https://mpv.io/manual/stable/#embedding-into-other-programs) on Windows and Linux. Windows expects an x64 `libmpv-2.dll` beside the app and checks for client API 2.6 or later in the 2.x series. The experimental Linux path uses the distribution’s libmpv 2.x. mpv builds can differ in license, linking, codec support and bundled dependencies; consult [mpv's licensing notices](https://github.com/mpv-player/mpv/blob/v0.42.0/Copyright) and the notices and source for the particular runtime you independently choose. [FFmpeg licensing](https://ffmpeg.org/legal.html) applies to the selected build as well.

The Windows build guide requires a separately supplied runtime. Do not distribute a compiled copy as an official Fio release: the runtime and complete companion libraries, licensing, attribution, exact corresponding source, patches and build recipes, and signing must be approved for that specific package.

## Rust crates

Cargo.lock records the exact source dependencies and checksums. Dependency source distributions carry their own notices and terms. The app uses [tiny-skia](https://github.com/linebender/tiny-skia) 0.12.0 and tiny-skia-path to rasterize original Fio graphics; their [BSD-3-Clause notice](docs/TINY-SKIA-LICENSE.txt) is included. Other principal crates include libloading, serde, serde_json, url, ring, windows and windows-sys; see their source packages for applicable notices. No font files are bundled: the native shell and website use installed system fonts.

## Project imagery

The Fio mark, viewing LUT, and *Last Light* procedural demo are original project assets. The site uses real application captures of the supplied synthetic Last Light fixture. The fixture generator is `bench/last_light.py`; public source does not include media binaries. No third-party movie footage, vendor branding, personal media or tracking script is used on the website.
#!/usr/bin/env python3
"""Build a developer .app against locally installed Homebrew libraries.

This command never installs packages, changes signing, or uploads a release.
A native run of the exact bundled executable is mandatory.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import struct
import subprocess
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
ARCHES = {"arm64": ("aarch64-apple-darwin", "/opt/homebrew"),
          "x86_64": ("x86_64-apple-darwin", "/usr/local")}


def command(*args, **kwargs):
    return subprocess.run(args, cwd=ROOT, check=True, stdout=subprocess.PIPE,
                          text=True, **kwargs).stdout.strip()


def build(arch):
    target, prefix = ARCHES[arch]
    mpv = Path(prefix) / "opt/mpv/lib/libmpv.2.dylib"
    if not mpv.is_file():
        raise SystemExit(f"Missing the native Homebrew libmpv at {mpv}")
    command("lipo", mpv, "-verify_arch", arch)
    metadata = json.loads(command("cargo", "metadata", "--locked", "--no-deps", "--format-version=1"))
    package, = [p for p in metadata["packages"] if Path(p["manifest_path"]) == ROOT / "Cargo.toml"]
    output = command("cargo", "build", "--release", "--bin", "FioPlayer", "--target", target,
                     "--locked", "--message-format=json-render-diagnostics")
    messages = [json.loads(row) for row in output.splitlines()]
    matching = [msg for msg in messages if msg.get("package_id") == package["id"]]
    artifact, = [m for m in matching if m.get("executable") and m["target"]["name"] == "FioPlayer"]
    script, = [m for m in matching if m["reason"] == "build-script-executed"]
    env = dict(script["env"])
    if env["FIO_MAC_RUNTIME_KIND"] != "development":
        raise SystemExit("This Homebrew bundle is for development only; it cannot assemble portable-runtime inputs.")
    if env["FIO_MAC_BREW"] != prefix:
        raise SystemExit("Build and Homebrew architectures differ.")
    return Path(artifact["executable"]), Path(script["out_dir"]), bundle_info(package["version"], env)


def media_types():
    """What the app opens, from the lists the player itself uses."""
    source = (Path(__file__).resolve().parents[2] / "src/media.rs").read_text(encoding="utf-8")
    found = []
    for name in ("VIDEO", "AUDIO", "LISTS", "QUEUES"):
        body = re.search(rf"pub const {name}: &\[&str\] = &\[(.*?)\];", source, re.S)
        found += re.findall(r'"([^"]+)"', body.group(1))
    return found


def bundle_info(base, env):
    # The same Rust ReleaseVersion::numeric() used by the Windows installer
    # provides an all-digit bundle build for both stable and nightly.
    version = env["FIO_BUILD_VERSION"]
    build_no = env["FIO_MAC_BUNDLE_BUILD"]
    numbered = r"[0-9]+\.[0-9]+\.[0-9]+"
    if not (re.fullmatch(numbered, base) and re.fullmatch(numbered, build_no)
            and re.fullmatch(re.escape(base) + r"(?:-nightly\.[1-9][0-9]*)?", version)):
        raise ValueError("Cargo and bundle versions differ.")
    nightly = version != base
    data = env["FIO_MAC_BREW"] + "/share"
    name = "Fio Nightly" if nightly else "Fio"
    return {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": name,
        "CFBundleExecutable": "FioPlayer",
        "CFBundleIconFile": "Fio.icns",
        "CFBundleIdentifier": "io.github.nowalski.Fio" + (".nightly" if nightly else ""),
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": name,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": base,
        "CFBundleVersion": build_no,
        # Offer Fio under Open With, without taking over any default app.
        # Extensions are ignored in an entry that names content types.
        "CFBundleDocumentTypes": [
            {
                "CFBundleTypeName": "Video or audio",
                "CFBundleTypeRole": "Viewer",
                "LSHandlerRank": "Alternate",
                "LSItemContentTypes": ["public.movie", "public.audio"],
            },
            {
                "CFBundleTypeName": "Media file",
                "CFBundleTypeRole": "Viewer",
                "LSHandlerRank": "Alternate",
                "CFBundleTypeExtensions": media_types(),
            },
        ],
        "FioBuildVersion": version,
        "LSApplicationCategoryType": "public.app-category.video",
        "NSHighResolutionCapable": True,
        "LSEnvironment": {
            "XDG_DATA_DIRS": data,
            "GSETTINGS_SCHEMA_DIR": data + "/glib-2.0/schemas",
        },
    }


def png(side, pixels):
    # Use the existing tiny-skia raster from build.rs; no Python imaging
    # dependency or interpolation is needed, even at 2x.
    def chunk(name, data):
        return (struct.pack(">I", len(data)) + name + data +
                struct.pack(">I", zlib.crc32(name + data)))
    stride = side * 4
    if len(pixels) != stride * side:
        raise ValueError("Wrong icon raster size.")
    raw = b"".join(b"\x00" + pixels[i:i + stride] for i in range(0, len(pixels), stride))
    ihdr = struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) +
            chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def iconset(folder, out_dir):
    folder.mkdir()
    for size in (16, 32, 128, 256, 512):
        for factor, suffix in ((1, ""), (2, "@2x")):
            side = size * factor
            data = (out_dir / f"mac-{side}.rgba").read_bytes()
            (folder / f"icon_{size}x{size}{suffix}.png").write_bytes(png(side, data))


def validate_probe(result):
    if not (result.get("platform") == "macos" and result.get("render") == "software-offscreen"
            and result.get("decoded_frames") == [76, 77] and result.get("seconds") == [3.04, 3.08]):
        raise ValueError(f"The native decoder did not return the expected marker frames: {result}")



def av_fixture(staging, marker):
    """Add synthetic audio, captions and two chapter markers for the UI gate."""
    captions = staging / "Test.srt"
    captions.write_text("1\n00:00:00,000 --> 00:00:05,500\nFio • caption test\n", encoding="utf-8")
    chapters = staging / "Test.ffmeta"
    chapters.write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=3000\ntitle=Intro\n"
                        "[CHAPTER]\nTIMEBASE=1/1000\nSTART=3000\nEND=6000\ntitle=Scene\n")
    clip = staging / "Playback check.mkv"
    command("ffmpeg", "-nostdin", "-loglevel", "error", "-n", "-i", marker,
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=6",
            "-i", captions, "-f", "ffmetadata", "-i", chapters,
            "-map", "0:v:0", "-map", "1:a:0", "-map", "2:s:0", "-map_chapters", "3",
            "-c:v", "copy", "-c:a", "pcm_s16le", "-c:s", "srt", "-disposition:s:0", "default",
            clip, timeout=35)
    return clip


def validate_draws(result, software):
    allowed = {"software"} if software else {"opengl", "software"}
    # A blank frame with an active caption track can advance callbacks. The
    # synthetic pattern has saturated color patches; accept neither missing
    # evidence nor a black frame drawn under white text.
    color = result.get("color_pixels")
    if not (result.get("platform") == "macos" and result.get("render") in allowed
            and type(color) is int and color > 12
            and result.get("mapped") is True and result.get("changed_samples", 0) >= 2
            and result.get("frames_after_load", 0) >= 2 and 0.3 < result.get("position", 0) < 6.1
            and result.get("audio_active") is True and result.get("captions_active") is True
            and result.get("chapter_count") == 2):
        raise ValueError(f"Native window did not verify picture, A/V, captions and chapters: {result}")


def assemble(staging, arch, fixture, src, out_dir, info):
    app = staging / (info["CFBundleName"] + ".app")
    contents = app / "Contents"
    exe = contents / "MacOS" / info["CFBundleExecutable"]
    resources = contents / "Resources"
    exe.parent.mkdir(parents=True)
    resources.mkdir()
    shutil.copy2(src, exe)
    for filename in ("LICENSE", "THIRD_PARTY.md"):
        shutil.copy2(ROOT / filename, resources / filename)
    plist = contents / "Info.plist"
    plist.write_bytes(plistlib.dumps(info))
    command("plutil", "-lint", plist)
    icons = staging / "Fio.iconset"
    iconset(icons, out_dir)
    command("iconutil", "-c", "icns", "-o", resources / "Fio.icns", icons)
    command("lipo", exe, "-verify_arch", arch)
    deps = command("otool", "-L", exe)
    # This is intentionally NOT a standalone distribution. Save the runtime
    # inventory outside the bundle for audit and require the local GTK build.
    if "libgtk-3" not in deps or "libgdk-3" not in deps or "OpenGL.framework" not in deps:
        raise ValueError("Missing a required macOS GUI framework.")
    env = dict(os.environ, **info["LSEnvironment"])
    version = command(exe, "--version", timeout=15, env=env)
    if version != "Fio " + info["FioBuildVersion"]:
        raise ValueError(f"Version mismatch: {version}")
    clip = av_fixture(staging, fixture)
    evidence = {"version": info["FioBuildVersion"], "arch": arch, "macos": platform.mac_ver()[0],
                "sha256": hashlib.sha256(exe.read_bytes()).hexdigest()}
    failures = []
    print("Playback proof: offscreen exact seek and frame step", flush=True)
    try:
        result = json.loads(command(exe, "--probe", fixture, timeout=25, env=env))
        validate_probe(result)
        evidence["probe"] = result
        print(json.dumps(result), flush=True)
    except (ValueError, subprocess.SubprocessError) as err:
        # Offscreen precision and mapped-window output are separate gates.
        # An early failure must not prevent collecting the other evidence.
        failures.append("offscreen")
        print(f"Playback proof failed: offscreen: {err}", flush=True)
    for mode, options in (("default", []), ("software", ["--software"]),
                          ("experimental_opengl", ["--experimental-opengl"])):
        print(f"Playback proof: {mode}", flush=True)
        try:
            receipt = json.loads(command(exe, "--private", *options, "--smoke", clip,
                                         timeout=30, env=env))
            validate_draws(receipt, mode != "experimental_opengl")
            if mode == "experimental_opengl" and receipt.get("render") != "opengl":
                raise ValueError("Opt-in OpenGL selected the software fallback.")
            evidence[mode] = receipt
            print(json.dumps(receipt), flush=True)
        except (ValueError, subprocess.SubprocessError) as err:
            print(f"Playback proof failed: {mode}: {err}", flush=True)
            if mode != "experimental_opengl":
                failures.append(mode)
            evidence[mode] = {"passed": False}
    if failures:
        raise SystemExit("Required native software playback proof failed: " + ", ".join(failures))
    return app, deps, evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, default=ROOT / "artifacts/fixtures/cfr-b.mp4")
    args = parser.parse_args()
    arch = platform.machine()
    if platform.system() != "Darwin" or arch not in ARCHES:
        raise SystemExit("Use a native macOS host. Cross-compilation cannot verify a Mac .app.")
    fixture = args.fixture.resolve(strict=True)
    exe, out_dir, info = build(arch)
    version = info["FioBuildVersion"]
    output = ROOT / "artifacts" / f"Fio-{version}-macOS-{arch}-development"
    if output.exists():
        raise SystemExit(f"Archive your earlier development build before rebuilding: {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        app, deps, evidence = assemble(Path(tmp), arch, fixture, exe, out_dir, info)
        output.mkdir()
        (output / "linked-libraries.txt").write_text(deps + "\n")
        (output / "native-check.json").write_text(json.dumps(evidence, indent=2) + "\n")
        dest = app.rename(output / app.name)
    print(f"Native frame probe and graphical smoke checks passed: {dest}")
    print("Requires local Homebrew libraries. Muted checks do not verify speaker output or physical display quality.")


if __name__ == "__main__":
    main()

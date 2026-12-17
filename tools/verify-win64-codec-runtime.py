#!/usr/bin/env python3
"""Check the linked Windows decoder list in a verified private/package directory."""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re

def verify(root):
    if os.name != "nt":
        raise SystemExit("Run this check against the packaged DLLs on Windows.")
    data = json.loads((root / "RUNTIME-MANIFEST.json").read_text(encoding="utf-8"))
    if data["schema"] != "fio-controlled-win64-runtime-v1":
        raise ValueError("Unexpected runtime receipt.")
    files = data["files"]
    for name, info in files.items():
        if not re.fullmatch(r"[a-z0-9][a-z0-9+_.-]*\.dll", name):
            raise ValueError(f"Unreviewed DLL name: {name}")
        with (root / name).open("rb") as dll:
            if hashlib.file_digest(dll, "sha256").hexdigest() != info["sha256"]:
                raise ValueError(f"Runtime DLL hash differs: {name}")
    if {p.name.lower() for p in root.glob("*.dll")} != set(files):
        raise ValueError("Unexpected DLL present or required DLL missing.")
    avcodec, = [root / x for x in files if re.fullmatch(r"(?:lib)?avcodec-\d+\.dll", x)]
    avformat, = [root / x for x in files if re.fullmatch(r"(?:lib)?avformat-\d+\.dll", x)]
    with os.add_dll_directory(root):
        flags = 0x00000100 | 0x00000800 # DLL load directory and System32 only
        codec = ctypes.CDLL(str(avcodec), winmode=flags)
        fmt = ctypes.CDLL(str(avformat), winmode=flags)
        for m, name in ((codec, "avcodec_configuration"), (codec, "avcodec_license")):
            getattr(m, name).restype = ctypes.c_char_p
        for m, name in (
            (codec, "avcodec_find_decoder_by_name"), (codec, "avcodec_find_encoder_by_name"),
            (fmt, "av_find_input_format"),
        ):
            fn = getattr(m, name)
            fn.argtypes = [ctypes.c_char_p]
            fn.restype = ctypes.c_void_p
        conf = codec.avcodec_configuration().decode("ascii")
        license_text = codec.avcodec_license().decode("ascii")
        enabled = {name: bool(codec.avcodec_find_decoder_by_name(name.encode("ascii")))
                   for name in ("h264","hevc","libdav1d","qoi","exr","dpx","jpeg2000","libjxl","libjxl_anim")}
        if "--enable-nonfree" in conf or "--enable-libzvbi" in conf or "GPL version 3" not in license_text:
            raise ValueError("Unexpected FFmpeg licensing configuration.")
        if not all(enabled[x] for x in ("h264","hevc","libdav1d","qoi","exr","dpx","jpeg2000")):
            raise ValueError(f"Baseline decoder family absent: {enabled}")
        jxl = data.get("jpegxl_still_decoder", False)
        jxl_encode = any(codec.avcodec_find_encoder_by_name(x) for x in (b"libjxl", b"libjxl_anim"))
        jxl_demux = bool(fmt.av_find_input_format(b"jpegxl_anim"))
        if enabled["libjxl"] != jxl or jxl and (enabled["libjxl_anim"] or jxl_encode or jxl_demux):
            raise ValueError("JPEG XL build doesn't meet its reviewed still-only configuration.")
    return {"runtime_dlls": len(files), "runtime_license": license_text, "ffmpeg_config": conf,
            "decoder_presence_not_a_playback_test": enabled, "jpegxl_animation_demux": jxl_demux,
            "jpegxl_encoder_enabled": bool(jxl_encode),
            "decoder_runtime_bytes": sum((root / f).stat().st_size for f in files)}

if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("payload", type=Path)
    a = p.parse_args()
    print(json.dumps(verify(a.payload.resolve(strict=True)), indent=2))

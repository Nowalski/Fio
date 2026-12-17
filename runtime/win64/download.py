"""Fetch reviewed pinned sources to an isolated build cache, never binaries.
Recorded hashes are required for all subsequent builds."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import hashlib
import json
import os
import re
import sys
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
CACHE = ROOT / "artifacts" / "runtime-win64" / ".downloads"
LOCK = Path(__file__).with_name("sources.json")
CPP = "https://codeload.github.com/"
def code(repo, rev):
    return f"{CPP}{repo}/tar.gz/{rev}"
ITEMS = [
    ("mpv", "mpv-b0841e8.tar.gz", code("mpv-player/mpv", "b0841e8c4d156b8403dc1876c4cbd9011eb583f3")),
    ("ffmpeg", "ffmpeg-9.1.tar.xz", "https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz"),
    ("ffmpeg-signature", "ffmpeg-9.1.tar.xz.asc", "https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz.asc"),
    ("ffmpeg-signer", "ffmpeg-devel.asc", "https://ffmpeg.org/ffmpeg-devel.asc"),
    ("dav1d", "dav1d-1.5.5.tar.xz", "https://download.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz"),
    ("zlib", "zlib-ng-2.3.3.tar.gz", code("zlib-ng/zlib-ng", "refs/tags/2.3.3")),
    ("shaderc", "shaderc-2026.5.tar.gz", code("google/shaderc", "refs/tags/v2026.5")),
    # Exact compiler revisions from shaderc v2026.5 DEPS. Its test-only
    # google/abseil/re2 dependencies aren't built.
    ("glslang", "glslang-d1af466.tar.gz", code("KhronosGroup/glslang", "d1af4663be4afac702c852479b233a93272165b9")),
    ("spirv-headers", "spirv-headers-fb13794.tar.gz", code("KhronosGroup/SPIRV-Headers", "fb1379425b16e58dcbdda7be0f8604a7f5cdce78")),
    ("spirv-tools", "spirv-tools-bae21b0.tar.gz", code("KhronosGroup/SPIRV-Tools", "bae21b0eccf2959ae63addd37723403a30eb1070")),
    ("spirv-cross", "spirv-cross-1.4.321.0.tar.gz", code("KhronosGroup/SPIRV-Cross", "refs/tags/vulkan-sdk-1.4.321.0")),
    # libplacebo exposes Vulkan stubs that still compile against these public headers.
    ("vulkan-headers", "vulkan-headers-1.4.321.0.tar.gz", code("KhronosGroup/Vulkan-Headers", "refs/tags/vulkan-sdk-1.4.321.0")),
    ("placebo", "libplacebo-7.387.0.tar.gz", code("haasn/libplacebo", "refs/tags/v7.387.0")),
    ("freetype", "freetype-2.14.3.tar.gz", code("freetype/freetype", "refs/tags/VER-2-14-3")),
    ("fribidi", "fribidi-1.0.16.tar.xz", "https://github.com/fribidi/fribidi/releases/download/v1.0.16/fribidi-1.0.16.tar.xz"),
    ("harfbuzz", "harfbuzz-14.2.0.tar.xz", "https://github.com/harfbuzz/harfbuzz/releases/download/14.2.0/harfbuzz-14.2.0.tar.xz"),
    ("ass", "libass-0.17.5.tar.gz", code("libass/libass", "refs/tags/0.17.5")),
    ("lcms", "lcms2-2.18.tar.gz", code("mm2/Little-CMS", "refs/tags/lcms2.18")),
    ("jpegxl", "libjxl-0.13.0.tar.gz", code("libjxl/libjxl", "5a7da83447212fe4900fc29ce97430b881caa67e")),
    ("brotli", "brotli-db24a98.tar.gz", code("google/brotli", "db24a98aed38a16de78cc05ca15cdd8dc2a0d92d")),
    ("highway", "highway-457c891.tar.gz", code("google/highway", "457c891775a7397bdb0376bb1031e6e027af1c48")),
    ("skcms", "skcms-96d9171.tar.gz", code("google/skcms", "96d9171c94b937a1b5f0293de7309ac16311b722")),
]
CAP = 100_000_000
def digest(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()

def collect(row):
    name, file, url = row[:3]
    path = CACHE / file
    part = path.with_suffix(path.suffix + ".download")
    if not path.is_file():
        for attempt in range(3):
            try:
                with urllib.request.urlopen(url, timeout=30) as response, part.open("wb") as output:
                    if not response.geturl().startswith("https://"):
                        raise ValueError("Unencrypted download redirect")
                    total = 0
                    while chunk := response.read(1024 * 1024):
                        total += len(chunk)
                        if total > CAP:
                            raise ValueError("Source archive too large")
                        output.write(chunk)
                os.replace(part, path)
                break
            except Exception as err:
                part.unlink(missing_ok=True)
                if attempt == 2:
                    raise RuntimeError(f"Cannot receive {name} from {url}") from err
                time.sleep(1 + attempt)
    sha = digest(path)
    if len(row) == 4 and sha != row[3]:
        raise ValueError(f"Hash mismatch: {file}")
    print(f"{name:17} {path.stat().st_size:11} {sha}", flush=True)
    return {"name": name, "file": file, "url": url, "sha256": sha}

if __name__ == "__main__":
    CACHE.mkdir(parents=True, exist_ok=True)
    discover = sys.argv[1:] == ["--record-candidate"]
    if discover:
        rows = ITEMS
    else:
        assert not sys.argv[1:], "Unexpected option"
        data = json.loads(LOCK.read_text(encoding="utf-8"))
        rows = [tuple(row[key] for key in ("name", "file", "url", "sha256")) for row in data]
        assert [r[:3] for r in rows] == ITEMS and all(re.fullmatch(r"[0-9a-f]{64}", r[3]) for r in rows)
    with ThreadPoolExecutor(max_workers=6) as pool:
        contents = list(pool.map(collect, rows))
    if discover:
        (CACHE / "observed.json").write_text(json.dumps(contents, indent=2) + "\n", encoding="utf-8")

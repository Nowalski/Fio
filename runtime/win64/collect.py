#!/usr/bin/env python3
"""Collect only the DLL import closure of our reviewed libmpv build."""
from pathlib import Path
import hashlib
import json
import os
import re
import shutil
import subprocess as sp

from jpegxl_record import RECORD, from_build

PREFIX = Path("/work/prefix/bin")
SRC = Path("/work/src")
CACHE = Path("/delivery/.downloads")
OUT = Path("/delivery/runtime")
TARGET = "x86_64-w64-mingw32"
SYSTEM = set("""advapi32 avicap32 avrt bcrypt bcryptprimitives cfgmgr32 combase comctl32 comdlg32
crypt32 d3d11 d3d9 d3d12 d3dcompiler_47 dbghelp dcomp dwmapi dwrite dxgi dxva2
gdi32 gdi32full imm32 iphlpapi kernel32 kernelbase ksuser mpr msvcrt
mswsock ncrypt ntdll ole32 oleacc oleaut32 opengl32 powrprof propsys psapi
rpcrt4 runtimeobject secur32 setupapi shcore shell32 shlwapi strmiids
ucrtbase user32 userenv usp10 uxtheme version winhttp winmm winspool
wintrust wldap32 ws2_32 wtsapi32""".split())
PATTERNS={
    "mpv": r"libmpv-2\.dll",
    "ffmpeg": r"(?:lib)?(?:avcodec|avformat|avfilter|avdevice|avutil|swresample|swscale|postproc)-\d+\.dll",
    "dav1d": r"libdav1d(?:-\d+)?\.dll",
    "zlib": r"(?:lib)?zlib(?:1|-\d+)?\.dll",
    "shaderc": r"(?:lib)?shaderc_shared\.dll",
    "spirv-cross": r"(?:lib)?spirv-cross-c-shared(?:-\d+)?\.dll",
    "placebo": r"(?:lib)?placebo(?:-\d+)?\.dll",
    "freetype": r"libfreetype(?:-\d+)?\.dll",
    "fribidi": r"libfribidi(?:-\d+)?\.dll",
    "harfbuzz": r"libharfbuzz(?:-\d+)?\.dll",
    "ass": r"libass(?:-\d+)?\.dll",
    "lcms": r"liblcms2(?:-\d+)?\.dll",
    "jpegxl": r"(?:lib)?jxl(?:_(?:cms|threads))?(?:-\d+(?:\.\d+)*)?\.dll",
    "brotli": r"(?:lib)?brotli(?:common|dec|enc)(?:-\d+(?:\.\d+)*)?\.dll",
    "mingw-w64": r"libwinpthread-\d+\.dll",
    "gcc": r"lib(?:gcc_s_seh|stdc\+\+|ssp)-\d+\.dll",
}
LICENSES={
    "mpv": ["Copyright", "LICENSE.GPL", "LICENSE.LGPL"],
    "ffmpeg": ["LICENSE.md", "COPYING.GPLv2", "COPYING.GPLv3", "COPYING.LGPLv2.1", "COPYING.LGPLv3"],
    "dav1d": ["COPYING"],
    "zlib": ["LICENSE.md"],
    "shaderc": ["LICENSE", "third_party/glslang/LICENSE.txt",
                "third_party/spirv-headers/LICENSE", "third_party/spirv-tools/LICENSE"],
    "spirv-cross": ["LICENSE"],
    "placebo": ["LICENSE"],
    "vulkan-headers": ["LICENSE.md", "LICENSES/Apache-2.0.txt", "LICENSES/MIT.txt"],
    "freetype": ["LICENSE.TXT", "docs/FTL.TXT", "docs/GPLv2.TXT"],
    "fribidi": ["COPYING"],
    "harfbuzz": ["COPYING"],
    "ass": ["COPYING"],
    "lcms": ["LICENSE"],
    "jpegxl": ["LICENSE", "PATENTS"],
    "brotli": ["LICENSE"],
    "highway": ["LICENSE"],
    "skcms": ["LICENSE"],
}
def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()

def system(name):
    return name.startswith(("api-ms-win-", "ext-ms-win-")) or name.removesuffix(".dll") in SYSTEM

def field(path):
    text=sp.check_output([TARGET+"-objdump","-p", path], text=True)
    imports=sorted({i.lower() for i in re.findall(r"DLL Name:\s+([^\s]+)",text)})
    if not imports:
        raise ValueError(f"No PE dependencies found: {path}")
    return imports

def owner(name):
    matches = [key for key, pattern in PATTERNS.items() if re.fullmatch(pattern,name)]
    if len(matches)!=1:
        raise ValueError(f"Unreviewed DLL {name}")
    return matches[0]

dlls={p.name.lower():p for p in PREFIX.glob("*.dll")}
assert "libmpv-2.dll" in dlls
seen={}
todo=["libmpv-2.dll"]
OUT.mkdir(exist_ok=True)
if any(OUT.iterdir()):
    raise RuntimeError("Use a fresh runtime output directory, not a mixed payload")
while todo:
    name=todo.pop()
    if name in seen:
        continue
    origin=owner(name)
    path=dlls.get(name)
    if path is None and origin in {"mingw-w64","gcc"}:
        answer=sp.check_output([TARGET+"-g++-posix","-print-file-name="+name], text=True).strip()
        path=Path(answer)
    if path is None or not path.is_file():
        raise RuntimeError(f"Unresolved runtime DLL: {name}")
    imports=field(path)
    print(f"{name} ({origin}) imports: {' '.join(imports)}",flush=True)
    for dep in imports:
        if not system(dep):
            todo.append(dep)
    out=OUT/name
    shutil.copyfile(path,out)
    sp.run([TARGET+"-strip","--strip-unneeded",out],check=True)
    seen[name]={"source":origin,"sha256":digest(out),"imports":imports}

notices = Path("/delivery/config/runtime-license-text")
notices.mkdir(exist_ok=True)
config = Path("/delivery/config/config.h")
uses_jxl = "#define CONFIG_LIBJXL 1" in config.read_text(encoding="utf-8").splitlines()
bundled_source = {"vulkan-headers"}
jxl_record_digest = None
if uses_jxl:
    if not any(x["source"] == "jpegxl" for x in seen.values()):
        raise ValueError("JPEG XL requested but its linked library is absent from the PE closure")
    # Highway and skcms are built into libjxl. Brotli can be static or
    # dynamic depending on the platform; attribute it either way.
    bundled_source |= {"jpegxl", "brotli", "highway", "skcms"}
    record = config.parent / RECORD
    record.write_text(
        json.dumps(from_build(Path("/work/build/jpegxl")), indent=2, sort_keys=True) + "\n",
        encoding="utf-8", newline="\n",
    )
    jxl_record_digest = digest(record)
for key in sorted({r["source"] for r in seen.values()} | bundled_source):
    if key in {"gcc","mingw-w64"}:
        # Packaging must independently provide the exact source archive
        # and distribution notices of any compiler/runtime DLL.
        print(f"Require Debian corresponding source and license: {key}",flush=True)
        continue
    dest=notices/key
    dest.mkdir(exist_ok=True)
    for rel in LICENSES[key]:
        path=SRC/key/rel
        if not path.is_file():
            raise FileNotFoundError(f"License file missing: {path}")
        out=dest/(rel.replace("/","-"))
        shutil.copyfile(path,out)

report={"schema":"fio-controlled-win64-runtime-v1","files":seen,
    "ffmpeg_config_sha256":digest(config),
    "jpegxl_still_decoder": uses_jxl,
    "extra_source_and_notices": sorted(bundled_source),
    "system_imports":sorted({i for v in seen.values() for i in v["imports"] if system(i)}),
    "source_lock_sha256":digest(Path("/recipe/sources.json"))}
if jxl_record_digest:
    report["jpegxl_config_sha256"] = jxl_record_digest
(Path("/delivery/config/runtime-imports.json")).write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
print("Runtime import closure confirmed; review notices, exact source, and test on Windows.",flush=True)

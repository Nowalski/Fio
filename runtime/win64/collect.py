#!/usr/bin/env python3
"""Collect only the DLL import closure of our reviewed libmpv build."""
from pathlib import Path
import hashlib
import json
import os
import re
import shutil
import subprocess as sp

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
for key in sorted({r["source"] for r in seen.values()} | {"vulkan-headers"}):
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
    "ffmpeg_config_sha256":digest(Path("/delivery/config/config.h")),
    "system_imports":sorted({i for v in seen.values() for i in v["imports"] if system(i)}),
    "source_lock_sha256":digest(Path("/recipe/sources.json"))}
(Path("/delivery/config/runtime-imports.json")).write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")
print("Runtime import closure confirmed; review notices, exact source, and test on Windows.",flush=True)

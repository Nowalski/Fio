"""Read chapters from the verified Fio runtime; only synthetic EPG-like samples."""
from pathlib import Path
import argparse
import ctypes as c
import hashlib
import json
import os
import subprocess as sp
import time

parser = argparse.ArgumentParser()
parser.add_argument("runtime", type=Path)
parser.add_argument("ffmpeg", type=Path)
parser.add_argument("scratch", type=Path)
args = parser.parse_args()
p = args.scratch.resolve()
p.mkdir(exist_ok=True, parents=True)
env = os.environ.copy()
run = lambda argv: sp.run(argv, check=True, cwd=p, env=env, capture_output=True, creationflags=sp.CREATE_NO_WINDOW)
v = p / "chapter-source.mp4"
run([str(args.ffmpeg.resolve()), "-nostdin", "-loglevel", "error", "-y", "-f", "lavfi",
     "-i", "color=c=blue:size=160x90:rate=5:d=22", "-c:v", "libx264", "-pix_fmt", "yuv420p", str(v)])
generated = [
    ("no-chapters", []),
    ("end-credits-only", [(19, 22, "End Credits")]),
    ("cold-open-and-opening-titles", [(0, 3, "Cold open"), (3, 6, "Opening Titles"), (6, 22, "Act I")]),
    ("generic-chapter", [(0, 19, "Chapter 1"), (19, 22, "End Credits")]),
    ("unbounded-opening-last", [(0, 3, "Cold open"), (3, 22, "Opening Titles")]),
    ("duplicate-boundary", [(0, 3, "Cold open"), (3, 3, "Opening Titles"), (3, 7, "Act I"), (7, 22, "Act II")]),
    ("late-opening-label", [(0, 15, "Act I"), (15, 19, "Opening Titles"), (19, 22, "End Credits")]),
    ("unnamed", [(0, 3, ""), (3, 22, "Act I")]),
]
paths = []
for name, rows in generated:
    in_meta = p / f"{name}.ffmetadata"
    dest = p / f"{name}.mkv"
    in_meta.write_text(";FFMETADATA1\n" + "".join(
        f"[CHAPTER]\nTIMEBASE=1/1000\nSTART={a*1000}\nEND={b*1000}\ntitle={label}\n"
        for a,b,label in rows), encoding="utf-8")
    run([str(args.ffmpeg.resolve()), "-nostdin", "-loglevel", "error", "-y", "-i", str(v),
         "-i", str(in_meta), "-map", "0:v:0", "-map_chapters", "1", "-map_metadata", "1", "-c", "copy", str(dest)])
    paths.append(dest)

dll = args.runtime.resolve() / "libmpv-2.dll"
digest = hashlib.sha256(dll.read_bytes()).hexdigest()
dep_dir = os.add_dll_directory(str(dll.parent))
m = c.CDLL(str(dll), winmode=0x100|0x800)
vp, cp = c.c_void_p, c.c_char_p
m.mpv_create.restype = vp
m.mpv_set_option_string.argtypes = [vp, cp, cp]
m.mpv_initialize.argtypes = [vp]
m.mpv_command.argtypes = [vp, c.POINTER(cp)]
class Event(c.Structure):
    _fields_ = [("id", c.c_int), ("error", c.c_int), ("reply", c.c_uint64), ("data", vp)]
m.mpv_wait_event.argtypes = [vp, c.c_double]
m.mpv_wait_event.restype = c.POINTER(Event)
m.mpv_get_property_string.argtypes = [vp, cp]
m.mpv_get_property_string.restype = vp
m.mpv_free.argtypes = [vp]
m.mpv_terminate_destroy.argtypes = [vp]

def inspect(path):
    ctx = m.mpv_create()
    assert ctx
    try:
        for k, v in (("config", "no"), ("load-scripts", "no"), ("vo", "null"), ("ao", "null"),
                     ("hwdec", "no"), ("pause", "yes"),
                     ("autoload-files", "no"), ("sub-auto", "no")):
            assert m.mpv_set_option_string(ctx, k.encode(), v.encode()) >= 0, k
        assert m.mpv_initialize(ctx) >= 0
        assert m.mpv_command(ctx, (cp * 4)(b"loadfile", str(path).encode(), b"replace", None)) >= 0
        expires = time.monotonic() + 5
        while time.monotonic() < expires:
            event = m.mpv_wait_event(ctx, 0.050).contents
            if event.id == 8: # FILE_LOADED
                break
            assert event.id != 7, event.error
        else:
            raise AssertionError("no FILE_LOADED")
        def get(prop, default=None):
            ptr = m.mpv_get_property_string(ctx, prop.encode())
            if not ptr:
                return default
            try:
                return c.string_at(ptr).decode()
            finally:
                m.mpv_free(ptr)
        return [(float(get(f"chapter-list/{i}/time")), get(f"chapter-list/{i}/title"))
                for i in range(int(get("chapter-list/count", "0")))]
    finally:
        m.mpv_terminate_destroy(ctx)

out = {}
for (name, expect), path in zip(generated, paths):
    table = inspect(path)
    assert table == [(float(at), label) for at, _, label in expect], (name, table)
    out[name] = table
results = {"runtime_dll_sha256": digest, "synthetic_chapters": out}
print(json.dumps(results, ensure_ascii=False, indent=2))
(p / "chapter-results.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")

"""Original synthetic episode groups for local intro QA; never reads real media."""
import argparse
from array import array
import math
import os
from pathlib import Path
import random
import subprocess
import wave

p = argparse.ArgumentParser()
p.add_argument("ffmpeg", type=Path)
p.add_argument("output", type=Path)
args = p.parse_args()
out = args.output.resolve()
out.mkdir(parents=True, exist_ok=True)
exe = str(args.ffmpeg.resolve())
rate = 8000
length = 120
theme_ms = 16800
offsets = (7063, 11517, 26737)

def generate(seed, ms):
    rnd = random.Random(seed)
    note = [118,141,159,218,267,328,410,575,680,862,1064,1350,1560,1960,2238,2701,3167]
    dst = array("h")
    size = ms * 8
    while len(dst) < size:
        total = rnd.randrange(1500, 5100)
        a = 2 * math.pi * rnd.choice(note) / rate
        b = 2 * math.pi * rnd.choice(note) / rate
        for n in range(min(total, size - len(dst))):
            fade = min(1.0, min(n, total - n) / 290)
            v = math.sin(n*a)*7100 + math.sin(n*b)*2400 + math.sin(n*2*a)*1030
            dst.append(round(v*fade))
    return dst

theme = generate(919301, theme_ms)
work = out / "_fixture_sources"
work.mkdir(exist_ok=True)
meta = work / "chapters.txt"
meta.write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1\nSTART=115\nEND=120\ntitle=End Credits\n", encoding="utf-8")
def episode(folder, title, ordinal, matching):
    folder.mkdir(exist_ok=True)
    wav = work / f"wave-{folder.name}-{ordinal}.wav"
    track = generate(3050 + ordinal * 59 + (0 if matching else 702), 50_000)
    track.extend(array("h",[0]) * (rate * length - len(track)))
    if matching:
        start = offsets[ordinal] * 8
        r = random.Random(4081 + ordinal)
        gain = (.7, .92, 1.14)[ordinal]
        for i, v in enumerate(theme):
            track[start+i] = round(15000*math.tanh(v*gain/15000)) + r.randint(-145, 145)
    with wave.open(str(wav), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(rate)
        f.writeframes(track.tobytes())
    ext, codec, ar, color = (
        ("mkv","aac",44100, "navy"),
        ("mp4","aac",48000,"maroon"),
        ("webm","libopus",48000,"teal"),
    )[ordinal]
    v = "libvpx-vp9" if ext == "webm" else "libx264"
    tune = ["-deadline", "realtime", "-cpu-used", "7"] if ext == "webm" else ["-preset", "ultrafast"]
    if ext == "webm":
        # Matroska container with .webm naming admits the exact mixed codec
        # intake without relying on WebM metadata chapter extensions.
        extra = ["-f", "matroska"]
    else:
        extra = []
    dest = folder / f"{title} S01E{9+ordinal:02d}.{ext}"
    cmd = [exe, "-hide_banner", "-nostdin", "-loglevel", "error", "-y",
           "-f","lavfi","-i",f"color=c={color}:s=160x90:r=5:d={length}",
           "-i",str(wav),"-i",str(meta),"-map","0:v:0","-map","1:a:0","-map_chapters","2",
           "-c:v",v,"-pix_fmt","yuv420p","-threads","2",*tune,
           "-c:a",codec,"-ar",str(ar),"-ac","2","-b:a","96k",*extra,str(dest)]
    subprocess.run(cmd, check=True, creationflags=subprocess.CREATE_NO_WINDOW if os.name=="nt" else 0)

for i in range(3):
    episode(out / "match", "Fio Synthetic", i, True)
    episode(out / "no-match", "Unrelated", i, False)
print("Generated 6 original 120-second episodes; anchor match 7.063–23.863s.")

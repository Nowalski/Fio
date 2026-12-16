"""Exercise both mpv surface paths. Verify real pixels, not just event timestamps."""
import argparse
from bisect import bisect_right
from hashlib import sha256
import json
from pathlib import Path
from statistics import median
import subprocess
from math import ceil

from PIL import Image, ImageStat
from fixtures import ROOT, OUT, read_id

def check(test, folder, matrix):
    clip = test["clip"]
    meta = test["info"]
    shots = test["captures"]
    if clip.endswith(".mkv"):
        if clip == "test-av.mkv":
            assert (meta["width"], meta["height"]) == (1920, 1080)
            assert meta["audio"] == "aac" and meta["subs"] and meta["audio_tracks"]
        elif clip == "hdr-signal.mkv":
            assert (meta["width"], meta["height"]) == (3840, 2160)
            assert meta["transfer"] == "pq" and meta["primaries"] == "bt.2020"
        with Image.open(folder/shots[0]["file"]) as image:
            assert ImageStat.Stat(image.convert("L")).stddev[0] > 10, "blank signal"
        return {"clip":clip, "decoder":meta["hw"], "vo":meta["vo"]}
    assert len(shots) == (110 if matrix else 10)
    ref = json.loads((OUT/Path(clip).with_suffix(".json")).read_text(encoding="utf-8"))
    assert ref["sha256"] == sha256((OUT/clip).read_bytes()).hexdigest()
    stamps = [r["ms"] for r in ref["frames"]]
    lookup = lambda ms: bisect_right(stamps, ms)-1
    start = lookup(280)
    expect = [0, lookup(119), lookup(120), lookup(121), start, start-1, start-2, start-3, start-2, lookup(120)]
    times, errors = [], []
    for index, row in enumerate(shots):
        if index < len(expect):
            want = expect[index]
        else:
            want = lookup(row["target_ms"])
            times.append(row["settled_ms"])
        with Image.open(folder/row["file"]) as im:
            got = read_id(im)
        at_ms = round(row["state"]["position"] * 1000)
        if got != want or at_ms != stamps[want]:
            errors.append((row["file"], row.get("target_ms"), got, want, at_ms, stamps[want]))
    report = {"clip":clip, "decoder":meta["hw"], "vo":meta["vo"], "markers":len(shots), "errors":errors}
    if times:
        report.update(settle_p50=round(median(times),2),settle_p95=round(sorted(times)[ceil(.95*len(times))-1],2))
    return report

def run(exe, matrix, previous):
    fail = 0
    summary = []
    for surface in ["native","d3d11"]:
        for mode in ["auto","sw"]:
            folder=ROOT/"artifacts"/f"proof-{surface}-{mode}"
            options=["--proof"]
            if surface=="d3d11": options.append("--d3d11")
            if mode=="sw": options.append("--software")
            if matrix: options.append("--matrix")
            if not previous:
                subprocess.run([str(exe.resolve()),*options],cwd=ROOT,check=True,timeout=150)
            report=json.loads((folder/"results.json").read_text(encoding="utf-8"))
            assert not report["error"] and not report["shutdown_error"],report["error"] or report["shutdown_error"]
            assert len(report["tests"]) == 4
            for test in report["tests"]:
                row=check(test,folder,matrix)
                assert row["vo"]==("libmpv" if surface=="d3d11" else "gpu-next")
                if mode=="sw": assert row["decoder"] in ("no","")
                fail+=len(row.get("errors",[]))
                summary.append(dict(mode=mode,surface=surface,**row))
                print(folder.name, row["clip"],row["decoder"],row.get("markers","smoke"),
                      row.get("settle_p50",""),row.get("settle_p95",""),row.get("errors",[])[:3],flush=True)
    (OUT.parent/"proof-summary.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8")
    if fail: raise SystemExit(f"{fail} wrong pixels or timestamps")
    print(f"PASS: {sum(r.get('markers',0) for r in summary)} frame checks plus 8 A/V or HDR signal checks")
if __name__=="__main__":
    ap=argparse.ArgumentParser()
    ap.add_argument("--exe",type=Path,default=ROOT/"target"/"release"/"FioPlayer.exe")
    ap.add_argument("--matrix",action="store_true")
    ap.add_argument("--previous",action="store_true")
    o=ap.parse_args()
    run(o.exe,o.matrix,o.previous)

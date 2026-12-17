"""Unscored, matched first-picture timing attribution for the completed round."""
import argparse
import json
import os
from pathlib import Path
import random
import statistics
import tempfile
from round1_benchmark import Observer, Trial, wait, json_file, digest

parser=argparse.ArgumentParser()
parser.add_argument("--baseline",type=Path,required=True)
parser.add_argument("--candidate",type=Path,required=True)
parser.add_argument("--observer",type=Path,required=True)
parser.add_argument("--fixtures",type=Path,required=True)
parser.add_argument("--out",type=Path,required=True)
parser.add_argument("--clip",default="hevc-2160p24.mp4")
p=parser.parse_args()
out=p.out.resolve()
out.mkdir(parents=True,exist_ok=False)
m=next(m for m in json.loads(p.fixtures.read_text()) if m["file"]==p.clip)
path=p.fixtures.resolve().parent/p.clip
assert digest(path)==m["sha256"]
bins={"A":p.baseline.resolve(),"B":p.candidate.resolve()}
arms=["AB"]*4+["BA"]*4
random.Random(157481).shuffle(arms)
windows=(
    ("window_and_hosts", "shell_start","shell_hosts_ready"),
    ("library", "engine_thread","engine_api"),
    ("new_player", "engine_api","engine_player"),
    ("populate_observers","engine_player","engine_drive"),
    ("open_prepare","engine_drive","engine_loadfile_call"),
    ("loadfile_enqueue","engine_loadfile_call","engine_loadfile_return"),
    ("mpv_real_load","mpv_start_file","mpv_file_loaded"),
    ("load_to_restart","mpv_file_loaded","mpv_first_restart"),
    ("shell_controls","shell_hosts_ready","shell_controls_ready"),
    ("shell_final_first_paint","shell_controls_ready","shell_visible"),
    ("inspect","engine_inspect_begin","engine_inspect_end"),
)
def run(arm, profile, obs, label):
    trace=(out/f"{label}-{arm}.json").resolve()
    os.environ["FIO_STARTUP_TRACE"]=str(trace)
    try:
        with Trial(bins[arm],path,profile,obs) as s:
            first,other=obs.marker(s.t0,m["token"],0)
            assert not other
            # Give native progress notices a bounded chance to land before exit.
            wait(lambda:s.info()["media"]["dimensions"]==[m["format"]["width"],m["format"]["height"]],"real video dimensions")
            ctx=s.shape()
    finally:
        os.environ.pop("FIO_STARTUP_TRACE",None)
    d=json.loads(trace.read_text())
    f=d["qpc_frequency"]
    marks=d["marks"]
    row={"first_picture_ms":first/1e6,"client":ctx}
    for name,a,b in windows:
        if a in marks and b in marks:
            row[name]=1000*(marks[b]-marks[a])/f
    return row
pairs=[]
with tempfile.TemporaryDirectory(prefix="fio-round1-trace-") as d:
    profiles={arm:Path(d)/arm for arm in bins}
    for p_profile in profiles.values():p_profile.mkdir()
    obs=Observer(p.observer.resolve())
    try:
        for k in ("A","B"):run(k,profiles[k],obs,"pilot")
        for i,order in enumerate(arms,1):
            b={"order":order}
            for arm in order:
                b[arm]=run(arm,profiles[arm],obs,f"{i:02}")
            pairs.append(b)
            print(i,b,flush=True)
    finally:
        obs.close()
names=[v[0] for v in windows]+["first_picture_ms"]
summary={k:{"baseline":round(statistics.median(z["A"][k] for z in pairs if k in z["A"]),3),
            "candidate":round(statistics.median(z["B"][k] for z in pairs if k in z["B"]),3),
            "paired_median_candidate_minus_baseline":round(statistics.median(z["B"][k]-z["A"][k] for z in pairs if k in z["A"] and k in z["B"]),3)}
         for k in names if all(k in z["A"] and k in z["B"] for z in pairs)}
receipt={"scope":"eight paired stage traces, neither scored nor physical scanout; diagnostics opt-in",
       "fixture_sha256":m["sha256"],"binaries":{k:digest(v) for k,v in bins.items()},"pairs":pairs,"summary":summary}
json_file(out/"attribution.json",receipt)
print(json.dumps(summary,indent=2),flush=True)

"""Project the fixed capture plan/receipt into Fio's predeclared paired gate."""
import argparse
import hashlib
import json
from pathlib import Path
from round1_benchmark import digest,json_file,SYNTHETIC

ap=argparse.ArgumentParser()
ap.add_argument("round",type=Path)
a=ap.parse_args()
root=a.round
capture_path=root/"capture-plan.json"
data=json.loads((root/"numbers.json").read_text())
capture=json.loads(capture_path.read_text())
context=digest(root/"measurement-context.json")
assert not capture["pilot"]
assert data["plan_sha256"]==digest(capture_path)
arm={k:hashlib.sha256(json.dumps(v,sort_keys=True,separators=(",",":")).encode()).hexdigest()
     for k,v in capture["bundle_digests"].items()}
spec={
    "welcome": ("welcome","spawn_to_welcome_ns","ns",50_000,8_000_000),
    "avc-first": (SYNTHETIC[0],"first_picture_ns","ns",30_000,8_000_000),
    "hevc-first": (SYNTHETIC[1],"first_picture_ns","ns",30_000,8_000_000),
    "hevc-seek": (SYNTHETIC[1],"seek_ns","ns",50_000,8_000_000),
    "avc-private": (SYNTHETIC[0],"private_median_bytes","bytes",50_000,16*1024**2),
    "hevc-private": (SYNTHETIC[1],"private_median_bytes","bytes",50_000,16*1024**2),
    "avc-output-drops": (SYNTHETIC[0],"output_drops","frames",0,1),
    "hevc-output-drops": (SYNTHETIC[1],"output_drops","frames",0,1),
}
planned={}
actual={}
for name,(fixture,key,unit,ppm,absolute) in spec.items():
    rows=data["runs"][fixture]
    assert len(rows)==24
    sha=capture["fixture_sha256"].get(fixture,hashlib.sha256(b"no media; stock welcome").hexdigest())
    expected={"welcome_control_ready":True} if fixture=="welcome" else {
        "known_correct_source_first_frame":0,"decoder":"d3d11va","video_output":"gpu-next",
    }
    if key=="seek_ns": expected["known_correct_source_seek_frame"]=120
    planned[name]={
        "fixture_sha256":sha,"unit":unit,"better":"lower",
        "relative_budget_ppm":ppm,"absolute_budget":absolute,"expected":expected,
        "orders":capture["orders"][fixture],
    }
    pairs=[]
    for i, r in enumerate(rows):
        assert r["order"]==planned[name]["orders"][i]
        group={"round":i+1,"order":r["order"]}
        for src,dst in [("A","baseline"),("B","candidate")]:
            row=r[src]
            if "error" in row:
                value={"error":"capture_failed"}
            elif r.get("geometry_mismatch") or row.get("transient_wrong_seek_marker"):
                value={"error":"wrong_output"}
            else:
                markers={"welcome_control_ready":row.get("welcome_ready")} if fixture=="welcome" else {
                    "known_correct_source_first_frame":row.get("first_frame"),
                    "decoder":row.get("decoder"),"video_output":row.get("renderer"),
                }
                if key=="seek_ns":markers["known_correct_source_seek_frame"]=row.get("seek_frame")
                value={"value":int(row[key]),"markers":markers} if markers==expected else {"error":"wrong_output"}
            group[dst]=value
        pairs.append(group)
    actual[name]={"fixture_sha256":sha,"pairs":pairs}
plan_file=root/"budget-plan.json"
json_file(plan_file,{"schema":"fio/performance-plan/v1","baseline_sha256":arm["A"],
                    "context_sha256":context,"cases":planned})
json_file(root/"budget-observations.json",{"schema":"fio/performance-run/v1",
          "plan_sha256":digest(plan_file),"baseline_sha256":arm["A"],"candidate_sha256":arm["B"],
          "context_sha256":context,"cases":actual})

"""Held-out comparison of exactly one app-local library preload change."""
import argparse
import bisect
import json
from pathlib import Path
import random
import tempfile
from round1_benchmark import Observer, block, welcome, digest, bundle, json_file, summarize, SYNTHETIC

p=argparse.ArgumentParser()
p.add_argument("--before",type=Path,required=True)
p.add_argument("--after",type=Path,required=True)
p.add_argument("--observer",type=Path,required=True)
p.add_argument("--fixtures",type=Path,required=True)
p.add_argument("--out",type=Path,required=True)
a=p.parse_args()
a.out.mkdir(parents=True,exist_ok=False)
bins={"A":a.before.resolve(),"B":a.after.resolve()}
ident={k:bundle(v) for k,v in bins.items()}
assert ident["A"]["FioPlayer.exe"]=="b97aef466d33b7414e26265eb6633504c7c26804b806fc0dd400c31b93d872de"
assert ident["A"]["FioPlayer.exe"]!=ident["B"]["FioPlayer.exe"]
assert {k:v for k,v in ident["A"].items() if k.endswith(".dll")}=={k:v for k,v in ident["B"].items() if k.endswith(".dll")}
m={r["file"]:r for r in json.loads(a.fixtures.read_text())}
for k in SYNTHETIC:assert digest(a.fixtures.parent/k)==m[k]["sha256"]
rng=random.Random(1615007)
cases=["welcome",*SYNTHETIC]
orders={k:["AB"]*12+["BA"]*12 for k in cases}
for o in orders.values():rng.shuffle(o)
plan={
    "claim_gate":"For 4K, paired median at least 8ms lower and bootstrap upper bound below zero; no wrong output, no meaningful Welcome/1080p/seek downside. Isolated source/runtime same otherwise.",
    "bundle":ident,"first_frame":0,"seek_frame":120,"fixtures":{c:m[c]["sha256"] for c in SYNTHETIC},
    "orders":orders,"observer":digest(a.observer),"runner":digest(Path(__file__)),
}
json_file(a.out/"plan.json",plan)
runs={c:[] for c in cases}
def save():
    json_file(a.out/"result.json",{"runs":runs,"summary":summarize(runs)})
with tempfile.TemporaryDirectory(prefix="fio-loader-validation-",dir=a.out,ignore_cleanup_errors=True) as d:
    profiles={k:Path(d)/k for k in bins}
    for path in profiles.values():path.mkdir()
    obs=Observer(a.observer.resolve())
    try:
        for case,o in orders.items():
            fixture=m.get(case)
            seek=bisect.bisect_right(fixture["times"],5+1e-8)-1 if case==SYNTHETIC[1] else None
            def run(arm):
                profile=profiles[arm]
                if fixture is None:return welcome(bins[arm],profile,obs)
                return block(bins[arm],a.fixtures.parent/case,fixture,profile,obs,seek,False)
            for k in bins:run(k)
            for i,order in enumerate(o,1):
                row={"order":order,"round":i}
                for arm in order:
                    try:row[arm]=run(arm)
                    except (AssertionError,RuntimeError,OSError) as exc:row[arm]={"error":str(exc)}
                if row["A"].get("client")!=row["B"].get("client"):row["geometry_mismatch"]=True
                runs[case].append(row)
                save()
                if i%6==0:print(case,i,flush=True)
    finally:obs.close()
print(json.dumps(summarize(runs),indent=2),flush=True)

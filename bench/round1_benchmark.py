"""Matched Windows product run. Requires exact verified bundles and synthetic
fixture manifest, psutil/pywin32, and the Fio measure_fio observer.
No installed applications are edited; only a process started here is closed."""
import argparse
import bisect
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import queue
import random
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import psutil
import win32con as wc
import win32gui as wg
import win32process as wp
from player_shutdown import close_player

N = 24
SEED = 1601501
EVAL_SEED = 170
SYNTHETIC = ("avc-1080p60.mp4", "hevc-2160p24.mp4")
SHARED_FLAGS = ["--private", "--pause", "--mute"]
BASE_ZIP = "95807502a9b9f5bc6551f5bd5cd166c53ea752bc2ef7836dd8e78fb549b29611"
BASE_EXE = "f9e391c340b402b6e20c40f73f69467d41efcc8ba596d8d45806dacd9aa8bfd0"
BASE_ENGINE = "fd4e98de80bb60efef6008d682abc0cd4791ceca7f3711cf11b651e8a0d007cc"
QPC = time.perf_counter_ns
MIB = 1024**2

def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def json_file(dst, obj):
    tmp = dst.with_suffix(dst.suffix+".tmp")
    tmp.write_text(json.dumps(obj,indent=2,sort_keys=True)+"\n", encoding="utf-8")
    tmp.replace(dst)

def bundle(exe):
    return {p.name:digest(p) for p in sorted(exe.parent.iterdir())
            if p.is_file() and (p == exe or p.suffix.lower()==".dll")}

def wait(pred, label, timeout=6, interval=.004):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        x=pred()
        if x is not None and x is not False and x != 0:
            return x
        time.sleep(interval)
    raise AssertionError(label)

def locate(pid):
    result=[]
    def scan(h,_):
        if wp.GetWindowThreadProcessId(h)[1]==pid and wg.GetClassName(h)=="Fio.Cinema.1" and wg.IsWindowVisible(h):
            result.append(h)
    wg.EnumWindows(scan,None)
    return result[0] if result else 0

class Observer:
    def __init__(self,path):
        start = subprocess.STARTUPINFO()
        start.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        start.wShowWindow = 0
        self.p = subprocess.Popen([str(path)], stdin=subprocess.PIPE,stdout=subprocess.PIPE,
            text=True,encoding="utf-8",bufsize=1,startupinfo=start)
        self.q = queue.Queue()
        threading.Thread(target=self._consume,daemon=True).start()
        self.barrier("ready")
    def _consume(self):
        for row in self.p.stdout:
            self.q.put(row.strip())
        self.q.put("error observer exited")
    def send(self, row):
        self.p.stdin.write(row+"\n")
        self.p.stdin.flush()
    def barrier(self, expected):
        end=time.monotonic()+8
        while time.monotonic()<end:
            row=self.q.get(timeout=max(.02,end-time.monotonic()))
            if row.startswith("error"):
                raise AssertionError(row)
            if row==expected:
                return
        raise AssertionError("observer barrier "+expected)
    def marker(self, t0, token, wanted, timeout=6):
        end=time.monotonic()+timeout
        prior=[]
        while time.monotonic()<end:
            try:row=self.q.get(timeout=max(.01,end-time.monotonic()))
            except queue.Empty:break
            if row.startswith("error"):
                raise AssertionError(row)
            if not row.startswith("frame "):
                continue
            _, qpc, actual_token, actual = row.split()
            tick, a, i = int(qpc)*100,int(actual_token),int(actual)
            if tick<t0 or a!=token:
                continue
            if tick > QPC()+35_000_000:
                raise AssertionError("capture clock mismatch")
            if wanted==i:
                return tick-t0, prior
            prior.append(i)
        raise AssertionError(f"no exact compositor marker {wanted}, prior ids {prior[-20:]}")
    def close(self):
        if self.p.poll() is None:
            self.send("quit")
            try:self.p.wait(timeout=5)
            except subprocess.TimeoutExpired:self.p.kill();self.p.wait(timeout=4)

class Trial:
    def __init__(self, exe, clip, profile, observer):
        self.o=observer
        self.clip=clip
        self.profile=profile
        start = subprocess.STARTUPINFO()
        start.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        start.wShowWindow = 4 # show this app window without activation
        self.t0=QPC()
        self.p=subprocess.Popen([str(exe),*SHARED_FLAGS,*([str(clip)] if clip else [])],
            cwd=profile, env=dict(os.environ,APPDATA=str(profile),LOCALAPPDATA=str(profile),USERPROFILE=str(profile)),
            startupinfo=start,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.spawn_ns=QPC()-self.t0
        self.h=0
        self.streaming_capture=False
        try:
            if self.clip is not None:
                self.o.send(f"watch {self.p.pid}")
                self.streaming_capture=True
            self.h=wait(lambda:locate(self.p.pid),"visible same-PID player")
            self.window_ns=QPC()-self.t0
            self.process=psutil.Process(self.p.pid)
        except BaseException as exc:
            self.close(exc)
            raise
    def __enter__(self):return self
    def __exit__(self,kind,exc,tb):self.close(exc)
    def stop_capture(self):
        if self.streaming_capture:
            self.streaming_capture=False
            self.o.send("stop")
            self.o.barrier("stopped")
            self.o.send("sync")
            self.o.barrier("synchronized")
    def request_close(self):
        try:
            h = self.h or locate(self.p.pid)
            if not h or wp.GetWindowThreadProcessId(h)[1] != self.p.pid:
                return False
            wg.PostMessage(h, wc.WM_CLOSE, 0, 0)
            return True
        except wg.error:
            return False
    def close(self, original_error=None):
        try:
            self.stop_capture()
        finally:
            try:
                close_player(self.p, self.request_close)
            except RuntimeError as exc:
                if original_error is not None:
                    raise RuntimeError(f"{original_error}. Cleanup: {exc}") from exc
                raise
    def shape(self):
        _,_,w,h=wg.GetClientRect(self.h)
        dpi=ctypes.windll.user32.GetDpiForWindow(ctypes.c_void_p(self.h))
        return [w,h,dpi]
    def cmd(self, i):
        wg.PostMessage(self.h,wc.WM_COMMAND,i,0)
    def key(self,key):
        wg.PostMessage(self.h,wc.WM_KEYDOWN,key,1)
        wg.PostMessage(self.h,wc.WM_KEYUP,key,0xC0000001)
    def info(self):
        folder=self.profile/"Fio Exports"
        before=set(folder.glob("Diagnostics*.json"))
        self.cmd(131)
        def read():
            for p in set(folder.glob("Diagnostics*.json"))-before:
                try:return json.loads(p.read_text(encoding="utf-8"))
                except (OSError,ValueError):continue
        return wait(read,"same-PID diagnostic receipt")

def block(exe,path,fixture,profile,obs,seek_id,do_steady):
    with Trial(exe,path,profile,obs) as tr:
        first, prior = obs.marker(tr.t0,fixture["token"],0)
        if prior:raise AssertionError(f"startup presented nonzero marker before source zero: {prior}")
        first_diag=tr.info()
        diag=first_diag["playback"]
        same_quality=first_diag["engine"]
        row={
            "process_spawn_ns":tr.spawn_ns,
            "spawn_to_window_ns":tr.window_ns,
            "first_picture_ns":first,
            "first_frame":0,"client":tr.shape(),"renderer":same_quality.get("video_output"),
            "engine_version":same_quality.get("mpv"),"ffmpeg_version":same_quality.get("ffmpeg"),"target_transfer":same_quality.get("reported_target"),
            "decoder":same_quality.get("decoder"),"decode_mode":same_quality.get("automatic_hwdec"),
            "stream_width":fixture["format"]["width"],"stream_height":fixture["format"]["height"],
        }
        if seek_id is not None:
            wait(lambda:wg.IsWindowEnabled(wg.GetDlgItem(tr.h,109)),"transport enabled")
            time.sleep(.065)
            start=QPC()
            tr.key(wc.VK_RIGHT)
            row["seek_ns"], row["seek_prior"] = obs.marker(start, fixture["token"], seek_id)
            row["seek_frame"]=seek_id
            if any(i not in {0,seek_id} for i in row["seek_prior"]):
                row["transient_wrong_seek_marker"]=True
            # Reset to identical known source zero before steady playback.
            start=QPC()
            tr.key(wc.VK_HOME)
            obs.marker(start,fixture["token"],0)
        if do_steady:
            tr.stop_capture()
            diag=tr.info()['playback']
            samples=[]
            t=QPC()
            tr.cmd(109)
            while (QPC()-t)/1e9<2.80:
                mem=tr.process.memory_info()
                samples.append([round((QPC()-t)/1e9,4),mem.private,mem.rss])
                time.sleep(.23)
            last=tr.info()
            p=last["playback"]
            if p["position_seconds"]<2.47 or p["position_seconds"]>3.4:
                raise AssertionError(("playback did not cover declared interval",p["position_seconds"]))
            dropped=p["drops"]-diag["drops"]
            if dropped<0:
                raise AssertionError(("mpv counter went backwards",diag["drops"],p["drops"]))
            row.update(output_drops=int(dropped), measured_to_seconds=p["position_seconds"],
                       decoded_engine_drop_counter=None,
                       private_median_bytes=int(statistics.median(v[1] for v in samples[2:])),
                       working_set_median_bytes=int(statistics.median(v[2] for v in samples[2:])),
                       private_sample_peak_bytes=max(v[1] for v in samples),
                       memory_samples=samples)
        return row

def welcome(exe, profile, obs):
    with Trial(exe,None,profile,obs) as tr:
        what=wait(lambda:wg.GetDlgItem(tr.h,105),"Welcome Open media button")
        wait(lambda:wg.IsWindowEnabled(what) and wg.IsWindowVisible(what),"Enabled welcome control")
        return {"process_spawn_ns":tr.spawn_ns,"spawn_to_welcome_ns":QPC()-tr.t0,
                "welcome_ready":True,"client":tr.shape()}

def summarize(runs):
    groups={}
    keys=("process_spawn_ns","spawn_to_window_ns","spawn_to_welcome_ns","first_picture_ns",
          "seek_ns","output_drops","private_median_bytes","working_set_median_bytes","private_sample_peak_bytes")
    for case, rows in runs.items():
        observed={}
        for key in keys:
            a=[];b=[];delta=[]
            for r in rows:
                x,y=r["A"].get(key),r["B"].get(key)
                if x is not None and y is not None:
                    a.append(x);b.append(y);delta.append(y-x)
            if not a:continue
            ci_rng=random.Random(EVAL_SEED)
            boot=sorted(statistics.median(ci_rng.choices(delta,k=len(delta))) for _ in range(5000))
            v=lambda d:[statistics.median(d),sorted(d)[math.ceil(.95*len(d))-1]]
            scale=1e6 if key.endswith("_ns") else MIB if key.endswith("_bytes") else 1
            conv=lambda values:[round(x/scale,3) for x in values]
            observed[key]={
                "paired":len(a),"baseline_median_p95":conv(v(a)),"candidate_median_p95":conv(v(b)),
                "paired_candidate_minus_baseline_median":conv([statistics.median(delta)])[0],
                "paired_percentile_bootstrap_95_ci":conv([boot[124],boot[4874]]),
                "display_unit":"ms" if key.endswith("_ns") else "MiB" if key.endswith("_bytes") else "frames",
            }
        observed["failures"]={arm:sum("error" in row[arm] for row in rows) for arm in ("A","B")}
        groups[case]=observed
    return groups

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("--baseline",type=Path,required=True)
    ap.add_argument("--candidate",type=Path,required=True)
    ap.add_argument("--observer",type=Path,required=True)
    ap.add_argument("--fixtures",type=Path,required=True)
    ap.add_argument("--out",type=Path,required=True)
    ap.add_argument("--pairs",type=int,default=N)
    ap.add_argument("--pilot",action="store_true")
    opt=ap.parse_args()
    n=opt.pairs
    if not opt.pilot and (n<N or n%2):raise ValueError("need at least 24 balanced pairs")
    out=opt.out.resolve()
    out.mkdir(parents=True,exist_ok=True)
    manifest=opt.fixtures.resolve()
    fixture={m["file"]:m for m in json.loads(manifest.read_text()) if m["file"] in SYNTHETIC}
    assert set(fixture)==set(SYNTHETIC)
    ins={"A":opt.baseline.resolve(),"B":opt.candidate.resolve()}
    dig={k:bundle(v) for k,v in ins.items()}
    assert dig["A"]["FioPlayer.exe"]==BASE_EXE and dig["A"]["libmpv-2.dll"]==BASE_ENGINE
    for f in fixture.values():assert digest(manifest.parent/f["file"])==f["sha256"]
    cases=["welcome",*SYNTHETIC]
    order={case:["AB"]*(n//2)+["BA"]*(n-n//2) for case in cases}
    rng=random.Random(SEED)
    for case in cases:rng.shuffle(order[case])
    meta={"baseline_official_zip_sha256":BASE_ZIP,"bundle_digests":dig,
          "collector_sha256":digest(Path(__file__)),"observer_sha256":digest(opt.observer),
          "fixture_sha256":{k:f["sha256"] for k,f in fixture.items()},
          "fixture_oracle_sha256":digest(manifest),"seed":SEED,"orders":order,
          "arm_A":"official stable Windows 0.1.5","arm_B":"frozen candidate",
          "cpu_threads":psutil.cpu_count(),"windows_build":sys.getwindowsversion().build,
          "flags":SHARED_FLAGS,"warm":True,"scope":"controlled isolated Windows app windows, no physical scanout",
          "seek":"paused 4K clip via Right arrow +5.000s and verify decoded marker; 1080p is <5s",
          "steady":"unmutated render options, steady play 2.8s, WGC stopped, no optional inspector, memory poll 230ms",
          "drop":"mpv frame-drop-count (video-output); no comparable 0.1.5 decoder-drop export",
          "ci":"paired block-resampling bootstrap of medians; raw failures retained",
          "pilot":opt.pilot}
    plan_file=out/"capture-plan.json"
    if plan_file.exists():raise FileExistsError("use fresh output path")
    json_file(plan_file,meta)
    runs={case:[] for case in cases}
    def emit():
        json_file(out/"numbers.json",{"plan_sha256":digest(plan_file),"runs":runs,"summary":summarize(runs)})
    with tempfile.TemporaryDirectory(prefix="fio-round1-",dir=out,ignore_cleanup_errors=True) as tmp:
        profile={k:Path(tmp)/k for k in ins}
        for p in profile.values():p.mkdir()
        obs=Observer(opt.observer.resolve())
        try:
            for case in cases:
                f=fixture.get(case)
                file=manifest.parent/case if f else None
                seek=bisect.bisect_right(f["times"],5.0+1e-7)-1 if case==SYNTHETIC[1] else None
                for arm in ("A","B"):
                    if case=="welcome":welcome(ins[arm],profile[arm],obs)
                    else:block(ins[arm],file,f,profile[arm],obs,seek,False)
                for i,seq in enumerate(order[case],1):
                    pair={"order":seq,"round":i}
                    for arm in seq:
                        try:
                            if f: res=block(ins[arm],file,f,profile[arm],obs,seek,True)
                            else:res=welcome(ins[arm],profile[arm],obs)
                        except (AssertionError,RuntimeError,TimeoutError,queue.Empty,psutil.Error) as ex:
                            res={"error":str(ex)}
                        pair[arm]=res
                    if "client" in pair["A"] and "client" in pair["B"] and pair["A"]["client"]!=pair["B"]["client"]:
                        pair["geometry_mismatch"]=True
                    runs[case].append(pair)
                    emit()
                    print(case,i,seq,[(k,pair[k].get("first_picture_ns",pair[k].get("spawn_to_welcome_ns")),pair[k].get("error")) for k in seq],flush=True)
        finally:
            obs.close()
    emit()
    print(json.dumps(summarize(runs),indent=2),flush=True)
if __name__=="__main__":main()

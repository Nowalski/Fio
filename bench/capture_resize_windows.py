"""Exercise the Windows optical observer without restarting across actual resizes.

The exact application and a generated moving clip are independent controls.
No global input, user media, desktop capture or installed app changes.
"""
import argparse
import json
from pathlib import Path
import queue
import tempfile
import time

import win32api as wa
import win32con as c
import win32gui as g

from round1_benchmark import Observer, QPC, digest, wait
from window_pin_windows import Player, fullscreen, key

COUNT = 8
MASK = c.SWP_NOACTIVATE | c.SWP_NOZORDER | c.SWP_NOOWNERZORDER


def read(obs, end):
    try:
        row = obs.q.get(timeout=max(0.01, end-time.monotonic()))
    except queue.Empty as exc:
        raise AssertionError("optical observer produced no expected event") from exc
    if row.startswith("error "):
        raise AssertionError(row)
    return row.split()


def marker_frames(obs, token, after, n=COUNT):
    end = time.monotonic()+5
    frames = []
    while time.monotonic() < end:
        msg = read(obs, end)
        if len(msg)!=4 or msg[0]!="frame":
            continue
        tick, clip, index = map(int,msg[1:])
        if clip==token and tick*100 >= after:
            frames.append((tick*100, index))
            if len(frames) == n:
                break
    assert len(frames)==n,frames
    assert all(a[0]<b[0] and a[1]<b[1] for a,b in zip(frames, frames[1:])),frames
    return frames


def pool_resize(obs, want):
    end = time.monotonic()+5
    seen = []
    while time.monotonic() < end:
        msg = read(obs,end)
        if len(msg)==3 and msg[0]=="resize":
            size = tuple(map(int,msg[1:]))
            seen.append(size)
            # WGC uses the visible DWM frame. Win32 outer rect also includes
            # non-visible resize edges, so sizes can differ by some pixels.
            if all(abs(a-b)<32 for a,b in zip(want,size)):
                return size
    raise AssertionError((want, seen))


def dimensions(hwnd):
    l,t,r,b = g.GetWindowRect(hwnd)
    return (r-l,b-t)


def place(hwnd, x,y,width,height):
    g.SetWindowPos(hwnd,0,x,y,width,height,MASK)
    wait(lambda: dimensions(hwnd)==(width,height), "native window reaches new size")


def probe(obs,p,token,want,name,change):
    start=QPC()
    change()
    reported = pool_resize(obs,want)
    frames = marker_frames(obs,token,start)
    return {"stage":name, "outer_pixels":want, "pool_pixels":reported,
            "first":frames[0][1], "last":frames[-1][1], "count":len(frames),
            "observation_first_ms":round((frames[0][0]-start)/1_000_000,3)}


def trial(obs,args,index):
    with tempfile.TemporaryDirectory(prefix="fio-observer-resize-") as temp:
        with Player(args.app,Path(temp),[args.video]) as p:
            mon = wa.GetMonitorInfo(wa.MonitorFromWindow(p.h,2))["Monitor"]
            ori = (mon[0]+140, mon[1]+140)
            full = (mon[2]-mon[0],mon[3]-mon[1])
            place(p.h,*ori,950,655)
            obs.send(f"watch-resize {p.proc.pid}")
            obs.barrier("watching")
            _,z = obs.marker(p.started,args.token,0)
            assert not z, z
            start=QPC()
            p.command(109)
            before = marker_frames(obs,args.token,start)
            rows=[]
            rows.append(probe(obs,p,args.token,(1300,840),"grow",lambda: place(p.h,*ori,1300,840)))
            small=(820,580)
            rows.append(probe(obs,p,args.token,small,"shrink",lambda: place(p.h,*ori,*small)))

            def enter():
                key(p.h,c.VK_F11)
                wait(lambda: fullscreen(p.h) and dimensions(p.h)==full,"native fullscreen")

            def exit_full():
                key(p.h,c.VK_ESCAPE)
                wait(lambda: not fullscreen(p.h) and dimensions(p.h)==small,"native fullscreen exit")

            rows.append(probe(obs,p,args.token,full,"fullscreen",enter))
            rows.append(probe(obs,p,args.token,small,"exit",exit_full))
            rows.append(probe(obs,p,args.token,full,"reenter",enter))
            rows.append(probe(obs,p,args.token,small,"second exit",exit_full))
            g.ShowWindow(p.h,c.SW_SHOWMINNOACTIVE)
            wait(lambda:g.IsIconic(p.h),"native minimize")
            g.ShowWindow(p.h,c.SW_SHOWNOACTIVATE)
            wait(lambda:not g.IsIconic(p.h) and dimensions(p.h)==small,"native restore")
            restored = marker_frames(obs,args.token,QPC())
            assert all(x["first"] > prev["last"] for prev,x in zip(rows,rows[1:])),rows
            assert rows[0]["first"]>before[-1][1] and restored[0][1]>rows[-1]["last"]
            assert g.GetWindowText(g.GetDlgItem(p.h,109)).startswith("Pause")
            obs.send("stop")
            obs.barrier("stopped")
            obs.send("sync")
            obs.barrier("synchronized")
            result={"trial":index, "initial_marker":0,
                    "normal_before": [before[0][1],before[-1][1],len(before)],
                    "resizes":rows,"after_minimize":[restored[0][1],restored[-1][1],len(restored)]}
            print(index,[r["pool_pixels"] for r in rows],[r["first"] for r in rows],flush=True)
            return result


def legacy(obs,args):
    with tempfile.TemporaryDirectory(prefix="fio-observer-static-") as temp:
        with Player(args.app,Path(temp),[args.video]) as p:
            obs.send(f"watch {p.proc.pid}")
            obs.barrier("watching")
            _,prior=obs.marker(p.started,args.token,0)
            assert not prior
            trigger=QPC()
            key(p.h,c.VK_RIGHT)
            _,seen=obs.marker(trigger,args.token,300)
            assert all(i in (0,300) for i in seen),seen
            obs.send("stop")
            obs.barrier("stopped")
            obs.send("sync")
            obs.barrier("synchronized")
            return {"start_marker":0,"paused_5s_60fps_marker":300,"interim_markers":seen}


def peer_smoke(obs,args):
    if args.peer_video is None:
        return None
    sha=digest(args.peer_video)
    with tempfile.TemporaryDirectory(prefix="fio-observer-peer-") as temp:
        with Player(args.app,Path(temp),[args.peer_video]) as p:
            obs.send(f"watch-peer {p.proc.pid} fio")
            obs.barrier("watching")
            _,prior=obs.marker(p.started,args.peer_token,0)
            assert not prior
            trigger=QPC()
            p.command(109)
            frames=marker_frames(obs,args.peer_token,trigger,12)
            obs.send("stop")
            obs.barrier("stopped")
            obs.send("sync")
            obs.barrier("synchronized")
    assert digest(args.peer_video)==sha
    return {"video_sha256":sha,"first":frames[0][1],"last":frames[-1][1],
            "count":len(frames)}


def main(args):
    assert 2 <= args.trials <= 20
    app_hash=digest(args.app)
    fixture_hash=digest(args.video)
    obs=Observer(args.observer)
    try:
        rows=[trial(obs,args,i+1) for i in range(args.trials)]
        original_protocol=legacy(obs,args)
        peer_protocol=peer_smoke(obs,args)
    finally:
        obs.close()
    assert digest(args.app)==app_hash and digest(args.video)==fixture_hash
    result={"app_sha256":app_hash, "observer_sha256":digest(args.observer),
            "video_sha256":fixture_hash,"same_process_runs":len(rows),"trials":rows,
            "legacy_protocol":original_protocol,"peer_fio_protocol":peer_protocol}
    args.output.write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    print(f"PASS: {len(rows)} independent app sessions on one observer; "
          f"{sum(len(r['resizes']) for r in rows)} actual resizes; legacy exact seek",flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("app","observer","video","output"):
        parser.add_argument("--"+name,type=lambda s:Path(s).resolve(),required=True)
    parser.add_argument("--token",type=int,required=True)
    parser.add_argument("--trials",type=int,default=6)
    parser.add_argument("--peer-video",type=lambda s:Path(s).resolve())
    parser.add_argument("--peer-token",type=int,default=1)
    main(parser.parse_args())


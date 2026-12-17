"""Muted Windows audio recovery smoke. Targets only private synthetic Fio windows."""
import argparse
import json
from pathlib import Path
import queue
import statistics
import struct
import subprocess
import tempfile
import time

from PIL import Image
import win32con as c
import win32gui as g

from capture_resize_windows import marker_frames
from round1_benchmark import Observer, QPC, digest, wait
from window_pin_windows import Player, key, window

RECONNECT = 224


def tool(p, name):
    return wait(lambda: (h if name in g.GetWindowText(h) else 0)
                if (h:=window(p.proc.pid,"Fio.Tools.1",p.h)) else 0,name)


def open_sound(p):
    key(p.h,ord("V"))
    return tool(p,"Sound")


def diag(p,profile):
    root=profile/"Fio Exports"
    old=set(root.glob("Diagnostics*.json"))
    p.command(131)
    def read():
        for f in set(root.glob("Diagnostics*.json"))-old:
            try:
                data=json.loads(f.read_text(encoding="utf-8"))
                if data["engine"]["audio_output"] == "wasapi":
                    return data
            except (OSError,ValueError):
                continue
        return None
    return wait(read,"valid private WASAPI diagnostic")


def control(hwnd, action):
    try:return g.GetDlgItem(hwnd,action)
    except g.error:return 0


def reconnect(h):
    b=wait(lambda: (x if g.IsWindowEnabled(x) else 0)
           if (x:=control(h,RECONNECT)) else 0,"Reconnect audio output is active")
    assert g.GetWindowText(b)=="Reconnect audio output"
    t=QPC()
    g.SendMessage(b,c.BM_CLICK,0,0)
    label=g.GetWindowText(b)
    wait(lambda:g.IsWindowEnabled(b) and g.GetWindowText(b)=="Reconnect audio output",
         "audio reconnect completes",timeout=5)
    elapsed=(QPC()-t)/1e6
    assert elapsed < 3600, (label,elapsed)  # 4 s expiry is not a success.
    return {"ui_completion_ms":round(elapsed,3),"reported_busy":label.startswith("Reconnecting")}


def screenshot(args,p,h):
    if args.screenshot is None:
        return
    raw=subprocess.check_output([str(args.screenshot),str(h),str(p.proc.pid),"tool"],timeout=5)
    width,height=struct.unpack_from("<II",raw)
    Image.frombuffer("RGB",(width,height),raw[8:],"raw","BGRX",0,1).save(
        args.output.parent/"Fio-Sound-Reconnect.png")


def settings(facts):
    return {k:facts["playback"][k] for k in ["paused","muted","volume_percent"]} | {
        k:facts["media"][k] for k in ["audio_id","audio_delay","audio_layout","audio_channels"]}


def assert_format(data,channels):
    assert data["media"]["audio_channels"]==channels, data["media"]
    assert data["engine"]["audio_output"]=="wasapi"
    output=data["engine"]["audio_output_format"]
    assert output["hz"]==48000 and output["layout"] and output["channels"] in (1,2), output
    if channels==6:
        assert output["layout"]=="stereo" and output["channels"]==2,output
    return output


def audio_only(args,trial):
    with tempfile.TemporaryDirectory(prefix="fio-audio-reset-only-") as tmp:
        profile=Path(tmp)
        with Player(args.candidate,profile,[args.audio]) as p:
            h=open_sound(p)
            wait(lambda:g.IsWindowEnabled(control(h,RECONNECT)),"audio-only output")
            key(p.h,c.VK_RIGHT)
            before=wait(lambda: (i if abs(i["playback"]["position_seconds"]-5.)<.002 else None)
                        if (i:=diag(p,profile)) else None,"paused exact 5 seconds")
            fmt=assert_format(before,6)
            invariant=settings(before)
            assert invariant["paused"] and invariant["muted"],invariant
            rows=[]
            for cycle in range(3):
                ack=reconnect(h)
                if trial==1 and cycle==0:
                    screenshot(args,p,h)
                after=diag(p,profile)
                assert settings(after)==invariant and assert_format(after,6)==fmt
                pos=after["playback"]["position_seconds"]
                assert abs(pos-5.)<.002, (invariant,after)
                rows.append(ack|{"position_seconds":pos})
            return {"source_layout":before["media"]["audio_layout"],"output":fmt,
                    "settings":invariant,"attempts":rows}


def av_session(args,obs,trial):
    with tempfile.TemporaryDirectory(prefix="fio-audio-reset-av-") as tmp:
        profile=Path(tmp)
        with Player(args.candidate,profile,[args.video]) as p:
            obs.send(f"watch {p.proc.pid}")
            obs.barrier("watching")
            obs.marker(p.started,args.token,0)
            h=open_sound(p)
            before=diag(p,profile)
            assert_format(before,6)
            p.command(601)  # same route as selecting the second embedded audio track.
            def mono_ready():
                item=diag(p,profile)
                return item if item["media"]["audio_id"]==2 and item["media"]["audio_channels"]==1 else None
            picked=wait(mono_ready,"mono track has negotiated its actual output")
            mono_format=assert_format(picked,1)
            p.command(346)  # The actual Sound sync action applies to video, not WAV.
            picked=wait(lambda: i if (i:=diag(p,profile))["media"]["audio_delay"]>0 else None,
                        "nonzero video audio sync offset")
            saved=settings(picked)
            assert saved["paused"] and saved["muted"],saved
            a=reconnect(h)
            pos=diag(p,profile)
            assert settings(pos)==saved and assert_format(pos,1)==mono_format
            assert abs(pos["playback"]["position_seconds"])<.002
            obs.send("stop")
            obs.barrier("stopped")
            snapshot_start=QPC()
            obs.send(f"watch {p.proc.pid}")
            obs.barrier("watching")
            obs.marker(snapshot_start,args.token,0)
            marker_start=QPC()
            p.command(109)
            before_frames=marker_frames(obs,args.token,marker_start,12)
            playing_before=diag(p,profile)
            assert playing_before["playback"]["muted"] and not playing_before["playback"]["paused"]
            t=QPC()
            b=reconnect(h)
            after_frames=marker_frames(obs,args.token,t,16)
            after=[]
            for _ in range(6):
                item=diag(p,profile)
                assert settings(item)==settings(playing_before),(item,playing_before)
                assert assert_format(item,1)==mono_format
                assert item["playback"]["position_seconds"]>=playing_before["playback"]["position_seconds"]
                after.append(item["playback"]["avsync_seconds"])
                time.sleep(.075)
            assert all(x is not None and abs(x)<.06 for x in after),after
            assert after_frames[-1][1] > before_frames[-1][1], (before_frames,after_frames)
            obs.send("stop")
            obs.barrier("stopped")
            return {"mono_track_preserved":2,"mono_output":mono_format,"paused_frame":0,"paused_ack":a,"playing_ack":b,
                    "playing_before_markers":[before_frames[0][1],before_frames[-1][1]],
                    "playing_after_markers":[after_frames[0][1],after_frames[-1][1]],
                    "avsync_before_seconds":playing_before["playback"]["avsync_seconds"],
                    "avsync_after_seconds":after}


def main(args):
    app_hash=digest(args.candidate)
    audio_hash=digest(args.audio)
    video_hash=digest(args.video)
    with tempfile.TemporaryDirectory(prefix="fio-audio-reset-baseline-") as tmp:
        with Player(args.baseline,Path(tmp),[args.audio]) as p:
            h=open_sound(p)
            assert not control(h,RECONNECT),"old player unexpectedly has a reconnect action"
            facts=diag(p,Path(tmp))
            assert facts["media"]["audio_channels"]==6 and "audio_output_format" not in facts["engine"]
    with tempfile.TemporaryDirectory(prefix="fio-audio-reset-empty-") as tmp:
        with Player(args.candidate,Path(tmp),[]) as p:
            h=open_sound(p)
            b=control(h,RECONNECT)
            assert b and not g.IsWindowEnabled(b), "reconnect was enabled or missing with no playing media"
    obs=Observer(args.observer)
    try:
        audio=[audio_only(args,n+1) for n in range(args.trials)]
        av=[av_session(args,obs,n+1) for n in range(args.trials)]
    finally:
        obs.close()
    assert digest(args.candidate)==app_hash and digest(args.audio)==audio_hash and digest(args.video)==video_hash
    result={"exact_candidate":app_hash,"exact_baseline":digest(args.baseline),
            "exact_observer":digest(args.observer),"audio_fixture":audio_hash,"video_fixture":video_hash,
            "baseline_missing_reconnect_and_output_layout":True,"empty_disabled":True,
            "audio_only":audio,"av":av,
            "avsync_median_seconds":statistics.median(v for a in av for v in a["avsync_after_seconds"])}
    args.output.write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(result,indent=2),flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("candidate","baseline","video","audio","observer","screenshot","output"):
        parser.add_argument("--"+name,type=lambda p:Path(p).resolve(),required=name!="screenshot")
    parser.add_argument("--token",type=int,required=True)
    parser.add_argument("--trials",type=int,default=3)
    main(parser.parse_args())


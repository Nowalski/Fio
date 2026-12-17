"""Generate known-ID playback material. Encoder and full-decode oracle are external to Fio."""
from fractions import Fraction
from hashlib import sha256
import argparse, json, subprocess as sp
from PIL import Image, ImageDraw
from fixtures import ROOT, FF, PROBE

WORK=ROOT/"artifacts"/"latency"
MANIFEST=WORK/"fixtures.json"
SOURCES=[
    ("avc-1080p60.mp4",1,1920,1080,60,240,"libx264","yuv420p",60),
    ("hevc-2160p24.mp4",2,3840,2160,24,192,"libx265","yuv420p10le",48),
    ("av1-2160p60.mkv",3,3840,2160,60,240,"libsvtav1","yuv420p10le",120),
]

def digest(p):
    with p.open("rb") as f: return sha256(f.read()).hexdigest()

def oracle(path,n,token):
    result=json.loads(sp.check_output([PROBE,"-v","error","-select_streams","v:0","-show_frames",
        "-show_streams","-show_entries","frame=pts,key_frame:stream=time_base,codec_name,width,height,pix_fmt",
        "-of","json",str(path)],timeout=60))
    stream=result["streams"][0]
    unit=Fraction(stream["time_base"])
    assert len(result["frames"])==n
    pixels=sp.check_output([FF,"-v","error","-i",str(path),"-an","-vf","scale=640:360,crop=640:2:0:310",
        "-fps_mode","passthrough","-pix_fmt","gray","-f","rawvideo","pipe:1"],timeout=90)
    assert len(pixels)==1280*n,(path,len(pixels))
    times=[]
    for i,row in enumerate(result["frames"]):
        at=pixels[i*1280:(i+1)*1280]
        bits=sum((at[36+37*j]>127)<<j for j in range(16))
        assert bits==(0b1101<<12 | token<<10 | i),(i,bits)
        times.append(float(row["pts"]*unit))
    assert times[0]==0 and all(a<b for a,b in zip(times,times[1:]))
    return stream, times, [i for i,f in enumerate(result["frames"]) if f["key_frame"]]

def make(force=False):
    if MANIFEST.is_file() and not force:
        rows=json.loads(MANIFEST.read_text())
        if all((WORK/r["file"]).is_file() and digest(WORK/r["file"])==r["sha256"] for r in rows):
            return rows
    WORK.mkdir(parents=True,exist_ok=True)
    rows=[]
    for name,token,w,h,fps,n,codec,pix,g in SOURCES:
        m=WORK/"marker.gray"
        with m.open("wb") as f:
            for i in range(n):
                im=Image.new("L",(640,32),1)
                d=ImageDraw.Draw(im)
                code=0b1101<<12 | token<<10 | i
                for j in range(16):
                    x=21+j*37
                    d.rectangle((x,0,x+29,31),fill=252 if code>>j&1 else 2)
                f.write(im.tobytes())
        path=WORK/name
        params={
            "libx264":["-preset","veryfast","-x264-params",f"scenecut=0:threads=4:keyint={g}:min-keyint={g}:bframes=2","-crf","16"],
            "libx265":["-preset","ultrafast","-x265-params",f"pools=4:frame-threads=2:keyint={g}:min-keyint={g}:scenecut=0:log-level=error","-crf","19","-tag:v","hvc1"],
            "libsvtav1":["-preset","10","-svtav1-params","lp=4","-crf","24"]
        }
        args=[FF,"-v","error","-y","-nostdin","-f","lavfi","-i",f"testsrc2=s={w}x{h}:r={fps}",
              "-f","rawvideo","-pixel_format","gray","-video_size","640x32","-framerate",str(fps),"-i",m,
              "-f","lavfi","-i","sine=frequency=450:sample_rate=48000",
              "-filter_complex_threads","2","-filter_complex",
              f"[1:v]scale={w}:{h*32//360}:flags=neighbor[marks];[0:v][marks]overlay=0:{h*296//360}[out]",
              "-map","[out]","-map","2:a","-t",str(Fraction(n,fps).numerator/Fraction(n,fps).denominator),
              "-g",str(g),"-c:v",codec,"-pix_fmt",pix,"-threads","4",*params[codec],"-c:a","aac",
              *([] if name.endswith(".mkv") else ["-movflags","+faststart"]),path]
        sp.run([str(x) for x in args],check=True,timeout=240)
        stream,times,keyframes=oracle(path,n,token)
        rows.append(dict(file=name,token=token,sha256=digest(path),bytes=path.stat().st_size,format=stream,times=times,keyframes=keyframes))
        print("Decoded",n,"known IDs:",name,path.stat().st_size,"bytes",keyframes,flush=True)
    m.unlink()
    MANIFEST.write_text(json.dumps(rows,indent=2)+"\n",encoding="utf-8")
    return rows
if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--force",action="store_true")
    print(len(make(p.parse_args().force)),"measured-source fixtures")

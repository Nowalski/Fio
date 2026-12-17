"""Two centered-marker SDR fixtures with independent FFmpeg decode oracles."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

from PIL import Image,ImageDraw
from fixtures import ROOT,FF,PROBE
from latency_fixtures import digest

OUT=ROOT/"artifacts"/"peer-media"
FILES=[("avc-1080p60.mp4",1,1920,1080,60,360,"libx264","yuv420p",60),
       ("hevc-2160p24.mp4",2,3840,2160,24,180,"libx265","yuv420p10le",48)]
def marker_word(token,i):
    return 0b1011011 | token<<7 | i<<9 | ((i*13 ^ i>>3 ^ token*17)&31)<<19

def make():
    OUT.mkdir(parents=True,exist_ok=True)
    ledger=OUT/"manifest.json"
    if ledger.exists():
        rows=json.loads(ledger.read_text())
        if len(rows)==len(FILES) and all((OUT/r["file"]).is_file() and digest(OUT/r["file"])==r["sha256"] for r in rows):
            return rows
    rows=[]
    for name,t,w,h,fps,count,codec,pix,gop in FILES:
        raw=OUT/"marker.gray"
        with raw.open("wb") as dst:
            for i in range(count):
                im=Image.new("L",(640,64),128)
                d=ImageDraw.Draw(im)
                word=marker_word(t,i)
                for j in range(24):
                    x=21+j*25
                    d.rectangle((x,0,x+21,63),fill=252 if word>>j&1 else 2)
                dst.write(im.tobytes())
        f=OUT/name
        param=["-preset","veryfast","-x264-params",f"scenecut=0:threads=4:keyint={gop}:bframes=2","-crf","18"] if codec=="libx264" else [
            "-preset","ultrafast","-x265-params",f"pools=4:frame-threads=2:keyint={gop}:min-keyint={gop}:scenecut=0:log-level=error","-crf","20","-tag:v","hvc1"]
        args=[FF,"-v","error","-nostdin","-y","-f","lavfi","-i",f"testsrc2=s={w}x{h}:r={fps}",
              "-f","rawvideo","-pixel_format","gray","-video_size","640x64","-framerate",str(fps),"-i",raw,
              "-filter_complex_threads","2","-filter_complex",
              f"[1:v]scale={w}:{h*64//360}:flags=neighbor[marks];[0:v][marks]overlay=0:(main_h-overlay_h)/2[out]",
              "-map","[out]","-an","-frames:v",str(count),"-c:v",codec,"-pix_fmt",pix,
              "-color_primaries","bt709","-color_trc","bt709","-colorspace","bt709",
              "-threads","4",*param,"-movflags","+faststart",f]
        subprocess.run([str(v) for v in args],check=True,timeout=150)
        payload=subprocess.check_output([str(FF),"-v","error","-i",str(f),"-an","-vf","scale=640:360,crop=640:2:0:180",
            "-fps_mode","passthrough","-pix_fmt","gray","-f","rawvideo","pipe:1"],timeout=75)
        assert len(payload)==1280*count,(name,len(payload))
        for i in range(count):
            actual=sum((payload[1280*i+32+25*j]>180)<<j for j in range(24))
            assert actual==marker_word(t,i),(name,i,actual)
        rows.append(dict(file=name,token=t,width=w,height=h,fps=fps,frames=count,gop=gop,codec=codec,pixel_format=pix,
                         transfer="bt709 SDR",audio=False,sha256=digest(f),independently_decoded_frames=count))
        print(name,count,rows[-1]["sha256"],flush=True)
    raw.unlink()
    ledger.write_text(json.dumps(rows,indent=2)+"\n",encoding="utf-8")
    return rows

if __name__=="__main__":
    make()

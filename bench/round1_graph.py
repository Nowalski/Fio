"""Render the verified benchmark JSON without re-running either player."""
import argparse
import json
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

p=argparse.ArgumentParser()
p.add_argument("measurements",type=Path)
p.add_argument("png",type=Path)
p.add_argument("--candidate",default="0.1.6 preview")
a=p.parse_args()
data=json.loads(a.measurements.read_text(encoding="utf-8"))
S=data["summary"]

def font(size, variant="regular"):
    root=Path("C:/Windows/Fonts")
    names={"regular":"segoeui.ttf","semibold":"seguisb.ttf","bold":"segoeuib.ttf",
           "mono":"consola.ttf"}
    path=root/names[variant]
    return ImageFont.truetype(str(path),size) if path.exists() else ImageFont.load_default(size=size)
W,H=1360,900
im=Image.new("RGB",(W,H),"#10171f")
d=ImageDraw.Draw(im)
green="#66e0bf"
grey="#a1afbf"
white="#f4f7fa"
border="#334452"
dim="#bac7d0"
main="#19242d"
def text(x,y,s,size=20,fill=white,variant="regular"):
    d.text((x,y),str(s),font=font(size,variant),fill=fill)
def lines(coords,fill):
    d.line(coords,fill,width=1)
d.rounded_rectangle((42,40,1318,254), radius=24, fill="#172932",outline=border)
text(75,69,"FIO   /   PLAYBACK LAB",22,green,"semibold")
text(75,109,"The new build, measured.",52,white,"bold")
text(78,186,"Windows  •  fresh processes, warm cache  •  correct on-screen frame markers",19,dim)
text(984,76,"ROUND 01",19,green,"mono")
text(984,123,"24 matched pairs per case",20,white,"semibold")
n_bad=sum(v["failures"]["A"]+v["failures"]["B"] for v in S.values())
text(984,156,f"{n_bad} failed recordings",18,dim)
legend=[(76,grey,"Official 0.1.5"),(322,green,a.candidate)]
for x,color,label in legend:
    d.rounded_rectangle((x,278,x+23,292),7,fill=color)
    text(x+35,269,label,20,dim)
text(754,274,"Medians  ·  lower is better",18,dim)
text(1120,274,"Paired Δ (95% CI)",18,dim,"semibold")

rows=[
 ("Welcome ready","welcome","spawn_to_welcome_ns"),
 ("1080p / H.264 first picture","avc-1080p60.mp4","first_picture_ns"),
 ("4K / HEVC first picture","hevc-2160p24.mp4","first_picture_ns"),
 ("4K / HEVC exact +5s seek","hevc-2160p24.mp4","seek_ns"),
 ("1080p private memory","avc-1080p60.mp4","private_median_bytes"),
 ("4K private memory","hevc-2160p24.mp4","private_median_bytes"),
 ("Video-output drops / 2.8s","hevc-2160p24.mp4","output_drops"),
]
for i,(label,case,key) in enumerate(rows):
    y=315+i*70
    rec=S[case][key]
    va=rec["baseline_median_p95"][0]
    vb=rec["candidate_median_p95"][0]
    delta=rec["paired_candidate_minus_baseline_median"]
    lo,hi=rec["paired_percentile_bootstrap_95_ci"]
    unit=rec["display_unit"]
    max_v=max(va,vb,1)
    truth=unit if unit not in {"frames"} else "fr"
    d.rounded_rectangle((55,y,1306,y+62),10,fill=main if i%2==0 else "#152029")
    text(77,y+17,label,18,white,"semibold")
    cap=lambda val:(f"{val:.1f} {truth}" if truth not in {"MiB","fr"} else f"{val:.1f} {truth}")
    for j,(value,color) in enumerate(((va,grey),(vb,green))):
        top=y+11+j*22
        wid=round(325*value/max_v)
        if wid>0:
            d.rounded_rectangle((440,top,440+wid,top+12),6,fill=color)
        text(790,top-5,cap(value),15,dim,"mono")
    col="#ffbc92" if lo>0 else green if hi<0 else dim
    text(970,y+17,f"{delta:+.1f}  [{lo:+.1f}, {hi:+.1f}] {truth}",16,col,"mono")
lines((64,823,1295,823),border)
text(74,841,"Observed compositor latency is not screen scan-out. Memory is private process commitment.",16,dim)
text(74,865,"Uncertainty is from paired runs. A sign-consistent small Δ is not necessarily a meaningful slowdown.",15,grey)
im.save(a.png)

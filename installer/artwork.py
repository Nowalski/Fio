"""Rasterize Fio's installed Windows icon and typography at native MSI sizes."""
from pathlib import Path
import argparse
from PIL import Image, ImageDraw, ImageFont

f=argparse.ArgumentParser()
f.add_argument("icon",type=Path)
f.add_argument("out",type=Path)
f.add_argument("--track",choices=("Stable","Nightly"),default="Stable")
args=f.parse_args()

def icon(n):
    with Image.open(args.icon) as source:
        return source.ico.getimage((256,256)).resize((n,n),Image.Resampling.LANCZOS)

def font(name,size):
    return ImageFont.truetype(name+".ttf",size)

nightly=args.track=="Nightly"
banner=Image.new("RGB",(493,58),"#f1effa" if nightly else "#eef8f6")
ink=ImageDraw.Draw(banner)
ink.rectangle((0,56,492,57),fill="#b29ae8" if nightly else "#7acfbf")
mark=icon(34)
banner.paste(mark,(441,12),mark)
banner.save(args.out/"banner.bmp")

wizard=Image.new("RGB",(493,312),"white")
rail=ImageDraw.Draw(wizard)
for y in range(312):
    p=y/311
    rail.line((0,y,163,y),fill=(9+round(8*p),18+round(18*p),28+round(24*p)))
for i in range(25):
    x=13+i*5
    a=2+int(27*(1-abs(i-12)/12)**2)
    rail.line((x,191-a,x,191+a),fill="#246b66",width=2)
mark=icon(66)
wizard.paste(mark,(48,52),mark)
rail.text((82,145),"FIO PLAYER",fill="#cdf9f0",font=font("segoeuib",12),anchor="mm")
rail.text((82,265),"NIGHTLY BUILD" if nightly else "WINDOWS PREVIEW",fill="#84a7af",font=font("segoeui",10),anchor="mm")
wizard.save(args.out/"dialog.bmp")
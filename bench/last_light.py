"""Last Light, an original procedural animation for the local Frame Lab.

A and B use identical camera geometry and two very different grades. Each
carries the same frame marker protocol as our separate validation clips,
so an incorrect frame is visible by eye *and* measurable from a window.
"""
from fractions import Fraction
from hashlib import sha256
from math import sin,cos
from random import Random
import json, subprocess as sp
from PIL import Image, ImageColor, ImageDraw
from fixtures import FF, PROBE, ROOT, COUNT, run, read_id, font

OUT = ROOT / "artifacts/demo"
W,H = 1280,720
HORIZON=425
INK="#071927"


def mix(a,b,t):
    a,b=map(ImageColor.getrgb,(a,b))
    return tuple(round(x+(y-x)*min(1,max(0,t))) for x,y in zip(a,b))


def gradient(draw,stops):
    for (y,a),(z,b) in zip(stops,stops[1:]):
        for row in range(y,z):
            draw.line((0,row,W,row),fill=mix(a,b,(row-y)/(z-y)))


def pine(d,x,y,height,c,rng):
    d.line((x,y,x,y-height),fill=c,width=max(1,int(height/47)))
    layers=8 if height>40 else 4
    for layer in range(layers):
        tip=y-height+layer*height*.73/layers
        r=height*(.039+.13*layer/layers)*rng.uniform(.64,1.25)
        h=height*.24
        d.polygon([(x,tip),(x-r,tip+h),(x-1,tip+h*.83),(x+r*.82,tip+h*1.06)],fill=c)


def landscape(night):
    rng=Random(483)
    im=Image.new("RGB",(W,H))
    d=ImageDraw.Draw(im)
    sky=["#101537","#383f86","#b375a7","#ffa482"] if night else ["#603f70","#d9726c","#ffac69","#ffe199"]
    gradient(d,[(0,sky[0]),(152,sky[1]),(304,sky[2]),(HORIZON,sky[3])])
    sun="#e0faff" if night else "#fff3ae"
    tx,ty=797,239
    for i in range(105):
        x,y=rng.randrange(W),rng.randrange(208)
        if night:
            d.ellipse((x,y,x+rng.choice((1,2)),y+1),fill="#758bbd" if i%4 else "#d7fbff")
    glow=ImageDraw.Draw(im,"RGBA")
    for r in range(155,64,-4):
        glow.ellipse((tx-r,ty-r,tx+r,ty+r),fill=(*ImageColor.getrgb(sun),4))
    d.ellipse((tx-73,ty-73,tx+73,ty+73),fill=sun)
    for j in range(45):
        x,y=rng.randrange(-80,W),rng.randrange(70,HORIZON-43)
        length=rng.randrange(50,315)
        glow.polygon([(x,y),(x+length*.31,y-rng.randrange(2,13)),(x+length,y+2),
                      (x+length*.2,y+4)],fill=(255,226,206,rng.randrange(14,42)))
    # Broken silhouettes, not a repeated triangle stamp.
    def peaks(points,c,noise=7):
        knots=[]
        for (x,y),(xx,yy) in zip(points,points[1:]):
            for j in range(x,xx,4):
                v=y+(yy-y)*(j-x)/(xx-x)+rng.uniform(-noise,noise)+sin(j*.078)*noise*.7
                knots.append((j,v))
        d.polygon(knots+[(W,HORIZON),(0,HORIZON)],fill=c)
    peaks([(0,326),(230,246),(432,318),(560,247),(662,322),(853,281),(905,225),(1092,318),(1286,184)],
          "#845d93" if night else "#ee8f65",4)
    ridge="#3f4881" if night else "#ba5962"
    peaks([(0,281),(106,213),(143,243),(318,107),(360,159),(375,153),(453,233),
           (497,226),(554,293),(590,285),(716,375),(882,324),(967,249),(1134,151),(1286,264)],ridge,5)
    lit="#8587bc" if night else "#ffbd81"
    shadow="#283665" if night else "#8b4862"
    d.polygon([(318,106),(284,204),(303,196),(226,287),(375,249),(339,197),(367,200)],fill=shadow)
    d.polygon([(318,108),(361,163),(376,156),(454,236),(392,211),(381,225),(338,163),(346,192),(303,161)],fill=lit)
    d.polygon([(318,108),(276,149),(285,147),(237,191),(302,158),(301,183),(322,144)],fill=lit)
    d.polygon([(1134,150),(1038,212),(1056,214),(1004,255),(1118,203),(1090,253)],fill=lit)
    d.polygon([(1134,152),(1131,230),(1141,203),(1215,294),(1262,279)],fill=shadow)
    mid="#273867" if night else "#774661"
    peaks([(0,250),(170,291),(263,284),(438,364),(554,342),(703,394),(870,362),(1034,283),(1288,250)],mid,4)
    headland="#142748" if night else "#3b3856"
    for x0,x1,base,tilt in [(0,625,340,83),(881,W,423,-92)]:
        line=[]
        for x in range(x0,x1,3):
            v=(x-x0)/(x1-x0)
            y=int(base+tilt*v+6*sin(x*.025))
            line.append((x,y))
            pine(d,x,y+3,rng.uniform(5,22),headland,rng)
        d.polygon(line+[(x1,HORIZON),(x0,HORIZON)],fill=headland)
    gradient(d,[(HORIZON,"#7787c0" if night else "#ffa476"),
                (494,"#345b92" if night else "#b6626f"),(620,"#12375d" if night else "#364c65"),(H,"#081c32")])
    for j in range(530):
        x,y=rng.randrange(W),rng.randrange(HORIZON,H)
        length=rng.randrange(8,88)
        glow.line((x,y,x+length,y),fill=(16,29,60,rng.randrange(15,99)),width=rng.choice((1,1,2)))
    for t in (0,1):
        d.polygon([(0,323+t*64),(116+t*52,389+t*56),(275-t*15,427+t*59),(0,469+t*37)],fill="#14283f")
    for i in range(80):
        x=rng.randrange(0,252)
        pine(d,x,389+.39*x,(1-x/252)*rng.uniform(18,118),"#14283f",rng)
    # Foreground silhouettes frame the boat, with an open centre for the wipe.
    for right in (False,True):
        edge=W if right else 0
        move=-1 if right else 1
        length=366 if right else 340
        d.polygon([(edge,456),(edge+move*length,604),(edge+move*length*1.31,H),(edge,H)],fill=INK)
        for i in range(63):
            a=rng.uniform(0,1)
            pine(d,edge+move*a*length,475+a*149,rng.uniform(24,228)*(1-a)+22,INK,rng)
        for a,h in [(23,335),(65,260),(140,182)]:
            pine(d,edge+move*a,544,h*(1.18 if right else .93),INK,rng)
    return im


def animate(base,night,frame):
    im=base.copy()
    d=ImageDraw.Draw(im)
    t=frame/25
    rng=Random(824)
    light="#b0f5fc" if night else "#ffe49c"
    for i in range(98):
        y=HORIZON+2+i*2
        amount=1-i/120
        x=798+(sin(i*15.31+2.4*t)*.6+cos(3.4*i+t)*.4)*48*amount
        n=rng.uniform(7,75)*amount*(.87+.1*cos(5*t+i))
        d.line((x-n,y,x+n*.6,y),fill=mix("#46538d" if night else "#8f5975",light,rng.uniform(.47,1)*amount),width=2)
    # The same little boat, birds and wave phase live at each display index.
    x=int(470+27*t)
    y=int(559+2.2*sin(2.4*t))
    for j in range(12):
        k=y+7+j*3
        d.line((x-25+j+9*sin(t+j),k,x+23-j,k),fill="#152c46",width=1)
    d.line((x-103,y+3,x+30,y+3),fill="#9ccbd0",width=1)
    d.polygon([(x-48,y-9),(x+56,y-9),(x+29,y+5),(x-32,y+5)],fill=INK)
    d.line((x,y-12,x,y-111),fill=INK,width=3)
    d.polygon([(x-4,y-103),(x-4,y-16),(x-48,y-16)],fill="#90bbdc" if night else "#fdd986")
    d.polygon([(x+3,y-92),(x+46,y-16),(x+3,y-16)],fill="#def7ff" if night else "#fff4d6")
    d.polygon([(x,y-111),(x-24,y-107),(x,y-102)],fill="#ff6e53")
    for j,(bx,by) in enumerate([(570,139),(619,122),(649,156)]):
        bx+=21*t
        a=sin(t*3.6+j)*6
        d.line((bx-11,by-a,bx,by+4,bx+11,by-a),fill=INK,width=3)
    # Small machine-readable ticks rather than a full-frame engineering slate.
    for j in range(10):
        px=(68+j*55)*2
        d.rounded_rectangle((px-9,648,px+9,660),3,fill="#fcfffb" if frame & (1<<j) else "#0b1b2d")
    d.rounded_rectangle((42,38,244,92),14,fill="#0a1727")
    d.text((61,74),"B    LUNAR" if night else "A    AMBER",anchor="ls",font=font(24),fill="#aeedf4" if night else "#ffd697")
    d.rounded_rectangle((1111,38,1236,102),14,fill="#0a1727")
    d.text((1173,66),f"{frame:03}",anchor="mm",font=font(40),fill="#ecf8ff")
    return im


def generate(night):
    base=landscape(night)
    slug="Lunar" if night else "Amber"
    path=OUT/(slug+".mp4")
    pts="7*floor(N/4)+mod(N,4)+gte(mod(N,4),2)" if night else "N"
    cmd=[FF,"-nostdin","-loglevel","error","-y","-f","rawvideo","-pixel_format","rgb24",
         "-video_size",f"{W}x{H}","-framerate","25","-i","pipe:0","-vf",f"setpts='{pts}',format=yuv420p",
         "-fps_mode","passthrough","-c:v","libx264","-g","75","-bf","2","-x264-params","b-adapt=0:scenecut=0:threads=3",
         "-crf","15","-video_track_timescale","1000","-movflags","+faststart",path]
    with sp.Popen(list(map(str,cmd)),stdin=sp.PIPE) as pipe:
        for frame in range(COUNT):
            pic=animate(base,night,frame)
            pipe.stdin.write(pic.tobytes())
        pipe.stdin.close()
        if pipe.wait():
            raise RuntimeError("Cannot encode demo")
    info=json.loads(run([PROBE,"-loglevel","error","-select_streams","v:0","-show_frames","-show_streams",
                         "-show_entries","frame=pts,pict_type:stream=time_base","-of","json",path]))
    timescale=Fraction(info["streams"][0]["time_base"])
    frames=info["frames"]
    assert len(frames)==COUNT and any(f["pict_type"]=="B" for f in frames)
    table=[]
    with sp.Popen([str(FF),"-loglevel","error","-i",str(path),"-fps_mode","passthrough","-f","rawvideo",
                   "-pix_fmt","gray","pipe:1"],stdout=sp.PIPE) as decode:
        for index,meta in enumerate(frames):
            raw=decode.stdout.read(W*H)
            marker=read_id(Image.frombytes("L",(W,H),raw))
            ms=40 * ((7*(index//4)+(0,1,3,4)[index%4]) if night else index)
            assert marker==index and meta["pts"]*timescale*1000==ms,(marker,index,meta)
            table.append(dict(index=index,ms=ms,picture=meta["pict_type"]))
        assert not decode.stdout.read() and decode.wait()==0
    data={"file":path.name,"sha256":sha256(path.read_bytes()).hexdigest(),"frames":table}
    path.with_suffix(".json").write_text(json.dumps(data,indent=2)+"\n",encoding="utf-8")
    print("PASS",slug,len(table),"verified frame identifiers and timestamps",path.stat().st_size,"bytes")


if __name__ == "__main__":
    OUT.mkdir(parents=True,exist_ok=True)
    generate(False)
    generate(True)
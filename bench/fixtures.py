"""Generate private test assets. Check display-order IDs and integer timestamps independently."""
from pathlib import Path
from fractions import Fraction
from hashlib import sha256
import argparse, json, os, shutil, subprocess as sp
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "artifacts" / "fixtures"
BIN = ROOT / ".runtime" / "ffmpeg" / "ffmpeg-n9.1-36-g6a99270c64-win64-gpl-shared-9.1" / "bin"
def local_tool(name):
    # The standalone source checkout can use an independently installed
    # FFmpeg with the required encoders. Nothing is downloaded by a test.
    if directory := os.environ.get("FIO_LAB_FFMPEG_BIN"):
        return Path(directory) / (name + (".exe" if os.name == "nt" else ""))
    pinned = BIN / (name + ".exe")
    return pinned if pinned.is_file() else (shutil.which(name) or name)

FF, PROBE = local_tool("ffmpeg"), local_tool("ffprobe")
WIDTH, HEIGHT = 640, 360
COUNT = 150

def font(size):
    try:
        return ImageFont.truetype("segoeuib.ttf", size)
    except OSError:
        return ImageFont.load_default(size)

def frame(index):
    im = Image.new("RGB", (WIDTH,HEIGHT), "#0b1421")
    d = ImageDraw.Draw(im)
    d.rectangle((0,300,WIDTH,HEIGHT), fill="#111f31")
    d.text((48,41), "Fio   /   FRAME CHECK", fill="#85e8d9", font=font(22))
    d.text((37,63), f"{index:03}", fill="#f5f5e8", font=font(132))
    d.text((48,235), "Presentation order     00–149", fill="#96a9c4", font=font(20))
    x = 345 + (index % 40)*6
    d.rounded_rectangle((x,120,x+40,180), radius=12, fill="#ff925e")
    for i in range(10):
        color = "#f5f5f5" if index & (1 << i) else "#080808"
        d.rectangle((46+i*55,310,90+i*55,343), fill=color)
    return im.tobytes()

def read_id(im):
    gray = im.convert("L").resize((WIDTH,HEIGHT))
    return sum((gray.getpixel((68+i*55,327))>127)<<i for i in range(10))

def run(args, data=None):
    return sp.run([str(x) for x in args],input=data,stdout=sp.PIPE,check=True).stdout

def generate(vfr):
    name = "vfr-b" if vfr else "cfr-b"
    output = OUT / (name+".mp4")
    # A 25 Hz base with capture gaps 1, 2, 1, 3. B-pictures make packet != display order.
    pts = "7*floor(N/4)+mod(N,4)+gte(mod(N,4),2)" if vfr else "N"
    frames = b"".join(frame(i) for i in range(COUNT))
    run([FF,"-nostdin","-hide_banner","-loglevel","error","-y","-f","rawvideo","-pixel_format","rgb24",
         "-video_size","640x360","-framerate","25","-i","pipe:0","-vf",f"setpts='{pts}',format=yuv420p",
         "-fps_mode","passthrough","-c:v","libx264","-g","75","-bf","2","-x264-params","b-adapt=0:scenecut=0:threads=2",
         "-crf","15","-video_track_timescale","1000","-movflags","+faststart",output],frames)
    info = json.loads(run([PROBE,"-loglevel","error","-select_streams","v:0","-show_frames","-show_streams",
                          "-show_entries","frame=pts,pict_type:stream=time_base","-of","json",output]))
    dt = Fraction(info["streams"][0]["time_base"])
    timings = info["frames"]
    assert len(timings)==COUNT and any(f["pict_type"]=="B" for f in timings)
    pixels = run([FF,"-loglevel","error","-i",output,"-fps_mode","passthrough","-f","rawvideo","-pix_fmt","gray","pipe:1"])
    stride = WIDTH*HEIGHT
    assert len(pixels)==COUNT*stride
    table = []
    for idx,meta in enumerate(timings):
        raw = pixels[idx*stride:(idx+1)*stride]
        decoded = read_id(Image.frombytes("L",(WIDTH,HEIGHT),raw))
        expect_ms = 40 * ((7*(idx//4)+(0,1,3,4)[idx%4]) if vfr else idx)
        assert decoded==idx and meta["pts"]*dt*1000==expect_ms,(decoded,idx,meta,expect_ms)
        table.append(dict(id=idx,pts=meta["pts"],ms=expect_ms,kind=meta["pict_type"],luma_sha256=sha256(raw).hexdigest()))
    payload = dict(file=output.name, sha256=sha256(output.read_bytes()).hexdigest(), time_base=str(dt), frames=table)
    (OUT/(name+".json")).write_text(json.dumps(payload,indent=2)+"\n",encoding="utf-8")
    print(name,len(table),[row["ms"] for row in table[:6]],payload["sha256"])

def media(full):
    run([FF,"-loglevel","error","-y","-f","lavfi","-i","testsrc2=size=1920x1080:rate=60:duration=12",
         "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=12","-c:v","libx264","-pix_fmt","yuv420p",
         "-threads","4","-preset","veryfast","-crf","23","-g","120","-c:a","aac","-metadata:s:a:0","language=eng",OUT/"test-av.mkv"])
    (OUT/"test-av.srt").write_text("1\n00:00:00,100 --> 00:00:06,000\nFio • subtitles\n\n2\n00:00:06,000 --> 00:00:11,800\nSecond half\n",encoding="utf-8")
    if full:
        # Tagged synthetic HDR transport test only; not a calibrated HDR reference.
        run([FF,"-loglevel","error","-y","-f","lavfi","-i","testsrc2=size=3840x2160:rate=24000/1001:duration=8",
             "-c:v","libx265","-pix_fmt","yuv420p10le","-g","48","-preset","ultrafast","-crf","22",
             "-x265-params","pools=4:frame-threads=2:log-level=error:repeat-headers=1:hdr10=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400",
             "-colorspace","bt2020nc","-color_trc","smpte2084","-color_primaries","bt2020",OUT/"hdr-signal.mkv"])
if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--full",action="store_true")
    opts=parser.parse_args()
    OUT.mkdir(parents=True,exist_ok=True)
    generate(False)
    generate(True)
    media(opts.full)
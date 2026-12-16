"""Generate Fio's original gentle Rec.709 RGB Cinema look, without external assets."""
import math
from pathlib import Path

N = 17

def clip(x):
    return min(1,max(0,x))

def transform(r,g,b):
    l=0.2126*r+0.7152*g+0.0722*b
    # Controlled contrast and taper on the endpoints preserve black and white.
    contrast=0.19*(l-0.5)*max(0,1.0-abs(2.0*l-1.0))
    saturation=0.93+0.06*l
    shoulder=0.075*math.sin(math.pi*l)**2
    cool=shoulder*(1.0-l)**2
    warm=shoulder*l*l
    return (clip(l+(r-l)*saturation+contrast+warm-0.52*cool),
            clip(l+(g-l)*saturation+contrast+0.14*warm+0.18*cool),
            clip(l+(b-l)*saturation+contrast+0.77*cool-0.29*warm))

def cube():
    header=['TITLE "Fio Cinema for Rec.709 SDR"','LUT_3D_SIZE '+str(N),
            'DOMAIN_MIN 0.0 0.0 0.0','DOMAIN_MAX 1.0 1.0 1.0']
    rows=[]
    for b in range(N):
        for g in range(N):
            for r in range(N):
                rgb=transform(r/(N-1),g/(N-1),b/(N-1))
                rows.append(" ".join(f"{x:.7f}" for x in rgb))
    assert rows[0]=="0.0000000 0.0000000 0.0000000"
    assert rows[-1]=="1.0000000 1.0000000 1.0000000"
    return "\n".join(header+rows)+"\n"

if __name__=="__main__":
    dest=Path(__file__).resolve().parents[1]/"assets"/"Fio-Cinema.cube"
    dest.parent.mkdir(exist_ok=True)
    dest.write_bytes(cube().encode("ascii"))

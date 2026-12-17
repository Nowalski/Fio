"""Generate an original six-second, 25 fps marker clip with FFmpeg alone."""
import argparse
from pathlib import Path
import subprocess


def generate(path):
    # A frame counter visible in the pixels, independent of playback time.
    filters = ["drawbox=x=0:y=300:w=640:h=60:c=0x111f31:t=fill"]
    for i in range(10):
        x = 46 + 55 * i
        filters.extend([
            f"drawbox=x={x}:y=310:w=45:h=34:c=black:t=fill",
            f"drawbox=x={x}:y=310:w=45:h=34:c=white:t=fill:enable='mod(floor(n/{2**i}),2)'",
        ])
    subprocess.run([
        "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-n",
        "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=6",
        "-vf", ",".join(filters), "-frames:v", "150",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "75", "-bf", "2",
        "-threads", "2", "-crf", "15", "-movflags", "+faststart",
        str(path),
    ], check=True)
    raw = subprocess.run([
        "ffmpeg", "-nostdin", "-loglevel", "error", "-i", str(path),
        "-pix_fmt", "gray", "-fps_mode", "passthrough", "-f", "rawvideo", "-",
    ], check=True, stdout=subprocess.PIPE).stdout
    if len(raw) != 150 * 640 * 360:
        raise SystemExit("Marker fixture did not have 150 frames")
    for n in range(150):
        bits = sum((raw[(n * 360 + 327) * 640 + 68 + i * 55] > 127) << i for i in range(10))
        if bits != n:
            raise SystemExit(f"Encoded frame {n} showed marker {bits}")
    print("Verified 150 encoded frame markers")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    generate(parser.parse_args().output)

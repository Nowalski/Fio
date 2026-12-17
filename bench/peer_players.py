"""Compare Fio with other installed Windows players on the same marked clips.

Each launch starts one player on a peer_fixtures.py clip and times process
start to the first correct frame the observer reads from that player's own
window (Windows.Graphics.Capture, never the desktop). A steady phase then
counts distinct frames over 2.5 seconds. See bench/PEER_PLAYERS.md.

Every player gets a throwaway APPDATA/LOCALAPPDATA/USERPROFILE. VLC also runs
with --ignore-config. MPC-HC keeps settings in the registry unless an ini file
sits beside its executable, so it only runs from such a portable copy. Only
windows of processes started here are closed.
"""
import argparse
import collections
import hashlib
import json
import math
import os
import platform
from pathlib import Path
import queue
import random
import statistics
import subprocess
import tempfile
import threading
import time

import psutil
import pywintypes
import win32api
import win32con as c
import win32gui as g
import win32process

from fixtures import ROOT, local_tool
from peer_fixtures import make, OUT

SEED = 451109
PLAYERS = ("fio", "baseline", "vlc", "mpc", "ffplay")
LAUNCH_SECONDS = 7


def hidden():
    start = subprocess.STARTUPINFO()
    start.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    start.wShowWindow = 0
    return start


def digest(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


class Observer:
    def __init__(self, exe):
        self.exe = exe

    def __enter__(self):
        self.p = subprocess.Popen([str(self.exe)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, text=True, encoding="utf-8", bufsize=1, startupinfo=hidden())
        self.lines = queue.Queue()

        def pump():
            for line in self.p.stdout:
                self.lines.put(line.strip())
            self.lines.put("error observer exited")
        threading.Thread(target=pump, daemon=True).start()
        assert self.lines.get(timeout=6) == "ready"
        return self

    def send(self, line):
        self.p.stdin.write(line + "\n")
        self.p.stdin.flush()

    def command(self, line, end, timeout=4):
        self.send(line)
        t = time.monotonic() + timeout
        while time.monotonic() < t:
            try:
                if self.lines.get(timeout=max(.02, t - time.monotonic())) == end:
                    return True
            except queue.Empty:
                break
        return False

    def __exit__(self, *_):
        if self.p.poll() is None:
            try:
                self.send("quit")
                self.p.wait(timeout=4)
            except (subprocess.TimeoutExpired, BrokenPipeError):
                self.p.kill()
                self.p.wait(timeout=4)


def targets(a):
    install = Path(os.environ.get("ProgramFiles", r"C:\Program Files"))
    out = {"fio": a.exe, "baseline": a.baseline,
           "vlc": a.vlc or install / "VideoLAN/VLC/vlc.exe",
           "mpc": a.mpc or install / "MPC-HC/mpc-hc64.exe",
           "ffplay": a.ffplay or Path(local_tool("ffplay"))}
    return {k: Path(v).resolve() if v else None for k, v in out.items()}


def version(player, exe):
    if player == "ffplay":
        try:
            first = subprocess.run([str(exe), "-version"], capture_output=True, text=True,
                startupinfo=hidden(), timeout=10).stdout.split("\n", 1)[0]
            return first.split()[2] if first.startswith("ffplay version") else "unknown"
        except (OSError, subprocess.SubprocessError, IndexError):
            return "unknown"
    try:
        info = win32api.GetFileVersionInfo(str(exe), "\\")
        ms, ls = info["FileVersionMS"], info["FileVersionLS"]
        return ".".join(map(str, (ms >> 16, ms & 65535, ls >> 16)))
    except (win32api.error, KeyError):
        return "unknown"


def unavailable(player, exe):
    if exe is None or not exe.is_file():
        return "not found; pass its path"
    if player == "mpc" and not exe.with_suffix(".ini").is_file():
        return (f"not in portable mode; copy the MPC-HC folder and create an empty {exe.with_suffix('.ini').name} "
                "beside the copy so your registry settings are not changed")
    return None


def host_snapshot():
    """Read metadata only; never change desktop power, audio or graphics settings."""
    screen = win32api.EnumDisplaySettings(None, -1)
    gpu = {}
    try:
        cmd = ["nvidia-smi", "--query-gpu=name,driver_version,utilization.gpu,memory.used,temperature.gpu",
               "--format=csv,noheader,nounits"]
        p = subprocess.run(cmd, capture_output=True, text=True, startupinfo=hidden(), timeout=6, check=True)
        gpu = {k: v.strip() for k, v in zip(["name", "driver", "busy_pct", "active_vram_mib", "temperature_c"],
                                            p.stdout.splitlines()[0].split(","))}
    except (OSError, subprocess.SubprocessError, IndexError):
        pass
    cpu = platform.processor()
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as reg:
            cpu = winreg.QueryValueEx(reg, "ProcessorNameString")[0].strip()
    except OSError:
        pass
    return dict(windows=platform.version(), cpu=cpu, ram_gib=round(psutil.virtual_memory().total / 2**30, 1),
                primary_width=screen.PelsWidth, primary_height=screen.PelsHeight,
                primary_mode_hz=screen.DisplayFrequency, cpu_percent=psutil.cpu_percent(.25), gpu=gpu)


def matching_windows(pid):
    windows = []

    def each(h, _):
        try:
            if (win32process.GetWindowThreadProcessId(h)[1] == pid and g.IsWindowVisible(h)
                    and not g.GetWindow(h, c.GW_OWNER)):
                windows.append(h)
        except pywintypes.error as exc:
            if exc.winerror != 1400:
                raise
    g.EnumWindows(each, None)
    return windows


def dimensions(pid):
    dims = []
    for h in matching_windows(pid):
        try:
            _, _, w, hgt = g.GetClientRect(h)
            if w > 320 and hgt > 200:
                dims.append((w, hgt))
        except g.error:
            pass
    return max(dims, key=lambda d: d[0] * d[1]) if dims else None


def argv(player, exe, media):
    if player in ("fio", "baseline"):
        return [str(exe), "--private", "--mute", str(media)]
    if player == "vlc":
        return [str(exe), "--ignore-config", "--no-one-instance", "--no-qt-privacy-ask",
                "--no-qt-recentplay", "--no-metadata-network-access", "--no-video-title-show",
                "--no-qt-video-autoresize", "--play-and-exit", str(media)]
    if player == "mpc":
        return [str(exe), "/new", "/play", "/close", str(media)]
    return [str(exe), "-loglevel", "error", "-autoexit", "-window_title", "FFplay benchmark", str(media)]


def launch(obs, player, exe, fixture, folder, pair, steady=False, pilot=False):
    source = OUT / fixture["file"]
    out = dict(player=player, clip=fixture["file"], pair=pair, phase="steady" if steady else "launch",
               source_fps=fixture["fps"], stage="pilot" if pilot else "test")
    env = dict(os.environ, APPDATA=str(folder), LOCALAPPDATA=str(folder), USERPROFILE=str(folder))
    try:
        t0 = time.perf_counter_ns()
        proc = subprocess.Popen(argv(player, exe, source), cwd=folder, env=env,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError as exc:
        return out | dict(problem="process did not launch", detail=str(exc.winerror))
    kind = "fio" if player == "baseline" else player
    obs.send(f"watch-peer {proc.pid} {kind}")
    records = []
    diagnostic = None
    seen = set()
    try:
        end = time.monotonic() + LAUNCH_SECONDS
        while time.monotonic() < end:
            try:
                row = obs.lines.get(timeout=min(.35, max(.02, end - time.monotonic())))
            except queue.Empty:
                if proc.poll() is not None:
                    diagnostic = f"launched process exited ({proc.returncode}) before valid video"
                    break
                continue
            if row.startswith("error"):
                diagnostic = row
                break
            if not row.startswith("frame "):
                continue
            _, stamp, token, i = row.split()
            token, i = int(token), int(i)
            ns = int(stamp) * 100
            received = time.perf_counter_ns()
            if ns < t0 or ns > received + 35_000_000 or token != fixture["token"] or not 0 <= i < fixture["frames"]:
                continue
            if not records:
                # A splash, invalid frame, brand graphic, or very late attach
                # is not counted as the first correct picture.
                if i >= math.ceil(0.40 * fixture["fps"]):
                    diagnostic = f"first verified marker was too late (frame {i})"
                    break
                out["first_client"] = dimensions(proc.pid)
                if not steady:
                    records.append((i, ns))
                    break
            if i in seen or (records and i <= records[-1][0]):
                continue
            seen.add(i)
            records.append((i, ns))
            if (i - records[0][0]) / fixture["fps"] >= 2.5:
                break
        if records:
            out["ms"] = round((records[0][1] - t0) / 1e6, 3)
            out["first_id"] = records[0][0]
        if steady:
            span = records[-1][0] - records[0][0] if len(records) > 1 else 0
            if span < 2.4 * fixture["fps"]:
                diagnostic = "no 2.5-second monotonic marker interval"
            else:
                seconds = (records[-1][1] - records[0][1]) / 1e9
                out.update(span_seconds=round(seconds, 4), source_span_frames=span,
                           observed_unique_frames=len(records), coverage=round((len(records) - 1) / span, 5),
                           observed_frames_per_second=round((len(records) - 1) / seconds, 3),
                           markers=[[i, round((q - t0) / 1e6, 3)] for i, q in records])
        if diagnostic:
            out["problem"] = diagnostic
        if not records and not diagnostic:
            out["problem"] = f"no validated displayed marker within {LAUNCH_SECONDS} seconds"
        return out
    finally:
        obs.send("stop")
        # A failed observer can send "stopped" before our request. Wait for
        # the separate barrier so no previous trial's messages carry over.
        try:
            if not obs.command("sync", "synchronized"):
                raise RuntimeError("capture observer did not re-synchronize")
        finally:
            if proc.poll() is None:
                try:
                    for h in matching_windows(proc.pid):
                        g.PostMessage(h, c.WM_CLOSE, 0, 0)
                    proc.wait(timeout=1.5)
                except (subprocess.TimeoutExpired, g.error):
                    # The Popen handle refers only to this new isolated process.
                    proc.kill()
                    proc.wait(timeout=4)


def pctl(values, p):
    return sorted(values)[math.ceil(p * len(values)) - 1]


def summarize(runs, fixtures, players):
    rows = {}
    rng = random.Random(SEED + 1)
    for clip in fixtures:
        fn = clip["file"]
        for k in players:
            here = [r for r in runs if r["clip"] == fn and r["player"] == k and r["stage"] == "test"]
            ls = [r for r in here if r["phase"] == "launch"]
            goods = [r for r in ls if "ms" in r and "problem" not in r]
            speed = [r for r in here if r["phase"] == "steady" and "coverage" in r and "problem" not in r]
            stat = dict(n=len(goods), attempts=len(ls), steady_n=len(speed),
                        steady_attempts=len([r for r in here if r["phase"] == "steady"]))
            if goods:
                stamp = [r["ms"] for r in goods]
                id0 = [r["first_id"] for r in goods]
                clients = collections.Counter(tuple(r["first_client"] or []) for r in goods)
                stat.update(p50=round(statistics.median(stamp), 2),
                            p95=round(pctl(stamp, .95), 2) if len(stamp) >= 20 else None,
                            first_marker_median=statistics.median(id0), first_marker_max=max(id0),
                            common_outer_client=list(clients.most_common(1)[0][0]))
            if speed:
                stat.update(coverage_percent=round(statistics.median(r["coverage"] for r in speed) * 100, 2),
                            observed_fps=round(statistics.median(r["observed_frames_per_second"] for r in speed), 2))
            if k != "fio":
                other = {r["pair"]: r["ms"] for r in goods}
                fio = {r["pair"]: r["ms"] for r in runs if r["clip"] == fn and r["player"] == "fio"
                       and r["stage"] == "test" and r["phase"] == "launch" and "ms" in r and "problem" not in r}
                d = [other[i] - fio[i] for i in sorted(set(other) & set(fio))]
                if len(d) >= 5:
                    b = sorted(statistics.median(rng.choices(d, k=len(d))) for _ in range(3000))
                    stat.update(paired_n=len(d), p50_difference_vs_fio_ms=round(statistics.median(d), 2),
                                bootstrap95_difference_vs_fio_ms=[round(b[75], 2), round(b[2924], 2)])
            rows.setdefault(fn, {})[k] = stat
    return rows


def run(a):
    output = a.output or OUT / ("peer-pilot.json" if a.pilot else "peer-results.json")
    if output.exists():
        raise SystemExit(f"{output} exists; choose a fresh --output so earlier results are kept.")
    if not a.observer.is_file():
        raise SystemExit("Build the observer first: cargo build --release --example measure_fio")
    fs = make()
    executables = targets(a)
    if unavailable("fio", executables["fio"]):
        raise SystemExit("Pass the Fio executable to test with --exe.")
    versions, skips, active, all_rows = {}, {}, {}, []
    rng = random.Random(a.seed)
    host_start = host_snapshot()
    with Observer(a.observer) as obs, tempfile.TemporaryDirectory(dir=OUT, ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        for player in a.players:
            exe = executables[player]
            if reason := unavailable(player, exe):
                skips[player] = reason
                print("SKIP", player, reason, flush=True)
                continue
            versions[player] = version(player, exe)
            (root / player).mkdir()
            active[player] = []
            for row in fs:
                trial = launch(obs, player, exe, row, root / player, -1, pilot=True)
                all_rows.append(trial)
                print("PILOT", json.dumps(trial), flush=True)
                if "ms" in trial and "problem" not in trial:
                    active[player].append(row["file"])
        if not a.pilot:
            for row in fs:
                order = [k for k in active if row["file"] in active[k]]
                if "fio" not in order or len(order) < 2:
                    continue
                for i in range(a.pairs):
                    rng.shuffle(order)
                    for k in order:
                        one = launch(obs, k, executables[k], row, root / k, i)
                        all_rows.append(one)
                        print("RUN", json.dumps(one), flush=True)
                for i in range(a.traces):
                    rng.shuffle(order)
                    for k in order:
                        one = launch(obs, k, executables[k], row, root / k, i, steady=True)
                        all_rows.append(one)
                        print("STEADY", json.dumps({key: v for key, v in one.items() if key != "markers"}), flush=True)
    proof = dict(
        collector_sha256=digest(__file__), observer_sha256=digest(a.observer), seed=a.seed, dataset=fs,
        player_versions=versions, player_sha256={k: digest(executables[k]) for k in active},
        host_start=host_start, host_end=host_snapshot(), attempts_per_cell=a.pairs, steady_runs_per_cell=a.traces,
        pilot_passed=active, skip_reasons=skips, summary=summarize(all_rows, fs, active), runs=all_rows)
    output.write_text(json.dumps(proof, indent=2) + "\n", encoding="utf-8")
    print("SUMMARY", json.dumps(proof["summary"]), flush=True)
    print("Wrote", output, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--exe", type=Path, required=True, help="FioPlayer.exe inside a complete Fio folder")
    p.add_argument("--baseline", type=Path, help="another FioPlayer.exe to include as 'baseline'")
    p.add_argument("--vlc", type=Path, help="vlc.exe (default: Program Files\\VideoLAN\\VLC)")
    p.add_argument("--mpc", type=Path, help="mpc-hc64.exe in a portable copy with mpc-hc64.ini beside it")
    p.add_argument("--ffplay", type=Path, help="ffplay.exe (default: the pinned FFmpeg used for fixtures)")
    p.add_argument("--observer", type=Path, default=ROOT / "target/release/examples/measure_fio.exe")
    p.add_argument("--output", type=Path)
    p.add_argument("--seed", type=int, default=SEED)
    p.add_argument("--pairs", type=int, default=22, help="shuffled launch rounds per clip")
    p.add_argument("--traces", type=int, default=3, help="steady-playback rounds per clip")
    p.add_argument("--players", nargs="+", choices=PLAYERS, default=["fio", "vlc", "mpc", "ffplay"])
    p.add_argument("--pilot", action="store_true", help="one launch per player and clip only")
    args = p.parse_args()
    if "baseline" in args.players and not args.baseline:
        p.error("--players baseline needs --baseline")
    run(args)

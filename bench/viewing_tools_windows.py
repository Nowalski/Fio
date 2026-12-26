"""Windows-only QA for subtitle search, the sleep timer and the letterbox crop.

Launches only the given Fio build with --private --mute and a throwaway
USERPROFILE/LOCALAPPDATA. Uses generated fixtures only. Captures only the
tested Fio windows (examples/capture_fio.rs), never the desktop. Drives the
real command router through WM_COMMAND, as menus and shortcuts do.

    python bench/viewing_tools_windows.py --exe FioPlayer.exe \
        --capture capture_fio.exe --ffmpeg ffmpeg.exe --out <scratch dir>
"""
import argparse
import ctypes
import json
import os
import struct
import subprocess
import tempfile
import time
from pathlib import Path

import win32con as c
import win32gui as gui
import win32process as proc

# Control and command IDs from src/chrome.rs and src/shell.rs.
CLOCK, PLAY, SCREENSHOT = 113, 109, 312
CUE_QUERY, CUE_ROWS, CUE_GO = 226, 227, 228
CUE_COPY, DELAY_UP = 253, 318
GO_TO_TIME, TIME, JUMP, ENTRY, NOTE, NOTES, NOTES_DEL = 461, 203, 123, 204, 125, 205, 328
CLOSE_TOOL = 118
QUEUE, SEARCH, LIST, PLAY_SELECTED, REMOVE = 102, 201, 202, 182, 122
CAP = 800  # first subtitle track
CROP_DETECT, CROP_APPLY, CROP_RESET = 235, 236, 237
SLEEP_BADGE = 252
SLEEP_END, SLEEP_FIRST_PRESET = 432, 434
SUB_SEARCH, CROP_WINDOW, SCOPES_WINDOW = 441, 442, 399
LB_GETCOUNT = 0x018B
LB_GETTEXT, LB_GETTEXTLEN, LB_SETCURSEL = 0x0189, 0x018A, 0x0186

SRT = """1
00:00:01,000 --> 00:00:02,000
Alpha line

2
00:00:04,000 --> 00:00:05,500
Beta <i>café</i> &amp; tea

3
00:00:06,000 --> 00:00:07,000
Gamma
"""


def wait(pred, label, timeout=10.0, interval=0.02):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = pred()
        if value:
            return value
        time.sleep(interval)
    raise AssertionError(f"timed out: {label}")


def windows(pid, cls):
    found = []

    def each(h, _):
        if (proc.GetWindowThreadProcessId(h)[1] == pid and gui.IsWindowVisible(h)
                and gui.GetClassName(h) == cls):
            found.append(h)

    gui.EnumWindows(each, None)
    return found


def fixtures(ffmpeg, root):
    root.mkdir(parents=True, exist_ok=True)
    clip = root / "Fio QA letterbox.mp4"
    second = root / "Fio QA second.mp4"
    # A 2.39:1 picture in a 16:9 frame: 92-pixel bars above and below.
    run = [ffmpeg, "-hide_banner", "-loglevel", "error", "-y"]
    subprocess.run(run + [
        "-f", "lavfi", "-i",
        "color=c=0x7890b0:s=1280x536:r=25:d=8,pad=w=1280:h=720:x=0:y=92:color=black",
        "-f", "lavfi", "-i", "sine=f=440:d=8", "-c:v", "libx264", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-shortest", str(clip)], check=True)
    subprocess.run(run + [
        "-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=3", "-c:v", "libx264",
        "-pix_fmt", "yuv420p", str(second)], check=True)
    (root / "Fio QA letterbox.srt").write_text(SRT, encoding="utf-8")
    return clip, second


class Fio:
    def __init__(self, exe, profile, files, paused=True, private=True):
        args = [str(exe), "--mute"] + (["--private"] if private else []) + (
            ["--pause"] if paused else [])
        self.p = subprocess.Popen(args + [str(f) for f in files], cwd=profile,
                                  env=dict(os.environ, USERPROFILE=str(profile),
                                           LOCALAPPDATA=str(profile)))
        self.h = wait(lambda: (windows(self.p.pid, "Fio.Cinema.1") or [0])[0], "player window")

    def command(self, action):
        gui.PostMessage(self.h, c.WM_COMMAND, action, 0)

    def text(self, cid, host=None):
        return gui.GetWindowText(gui.GetDlgItem(host or self.h, cid))

    def tool(self, caption):
        def found():
            for h in windows(self.p.pid, "Fio.Tools.1"):
                if gui.GetWindowText(h).startswith(caption):
                    return h
            return 0
        return wait(found, f"tool '{caption}'")

    def close(self):
        if self.p.poll() is None:
            gui.PostMessage(self.h, c.WM_CLOSE, 0, 0)
            try:
                self.p.wait(timeout=8)
            except subprocess.TimeoutExpired:
                self.p.kill()
                self.p.wait()
                raise
        assert self.p.returncode == 0, f"exit code {self.p.returncode}"


def capture(tool_exe, h, pid, kind=None):
    args = [str(tool_exe), str(h), str(pid)] + ([kind] if kind else [])
    raw = subprocess.run(args, check=True, capture_output=True).stdout
    w, hh = struct.unpack("<II", raw[:8])
    return w, hh, raw[8:]


def save_png(image, path):
    from PIL import Image

    w, h, data = image
    Image.frombuffer("RGBA", (w, h), data, "raw", "BGRA", 0, 1).convert("RGB").save(path)


def _size(path):
    """Image size once the file is completely written, else None."""
    from PIL import Image

    try:
        with Image.open(path) as image:
            image.load()
            return image.size
    except OSError:
        return None


def lit_span(image):
    """Widest run of lit pixels along the middle row and column of a BGRA
    capture, i.e. the visible picture width and height in device pixels."""
    w, h, data = image

    def lit(x, y):
        i = (y * w + x) * 4
        b, g, r = data[i], data[i + 1], data[i + 2]
        return (54 * r + 183 * g + 19 * b) >> 8 > 40

    def span(points):
        best = run = 0
        for p in points:
            run = run + 1 if lit(*p) else 0
            best = max(best, run)
        return best

    # The middle of the client picture area (the window frame is small).
    return (span((x, h // 2) for x in range(w)), span((w // 2, y) for y in range(h)))


def row_text(rows, index):
    # These native lists use LBS_HASSTRINGS. SendMessageW marshals the
    # Unicode row across processes. Never pass a buffer to a posted message.
    length = gui.SendMessage(rows, LB_GETTEXTLEN, index, 0)
    if length < 0:
        return ""
    buf = ctypes.create_unicode_buffer(length + 1)
    send = ctypes.windll.user32.SendMessageW
    send.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_void_p]
    send.restype = ctypes.c_ssize_t
    count = send(rows, LB_GETTEXT, index, buf)
    return buf.value if count >= 0 else ""


def subtitle_search(exe, capture_exe, profile, clip, out, report):
    fio = Fio(exe, profile, [clip])
    try:
        wait(lambda: "00:08" in fio.text(CLOCK), "clip loaded")
        fio.command(SUB_SEARCH)
        tool = fio.tool("Subtitle search")
        rows = gui.GetDlgItem(tool, CUE_ROWS)
        wait(lambda: gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 3, "three cues listed")
        time.sleep(0.3)
        save_png(capture(capture_exe, tool, fio.p.pid, "tool"), out / "subtitle-search-all.png")
        gui.SendMessage(gui.GetDlgItem(tool, CUE_QUERY), c.WM_SETTEXT, 0, "CAFE")
        wait(lambda: gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 1, "accent-folded match")
        copy = gui.GetDlgItem(tool, CUE_COPY)
        assert gui.IsWindowVisible(copy) and gui.IsWindowEnabled(copy)
        assert row_text(rows, 0).startswith("00:04.000")
        fio.command(DELAY_UP)
        delayed = wait(lambda: (t := row_text(rows, 0)).startswith("00:04.100") and t,
                       "accessible cue timestamp follows subtitle delay")
        assert "café" in delayed and gui.IsWindowEnabled(copy)
        fio.command(CUE_GO)
        clock = wait(lambda: (t := fio.text(CLOCK)).startswith("00:04") and t, "jumped to cue")
        time.sleep(0.4)
        save_png(capture(capture_exe, tool, fio.p.pid, "tool"), out / "subtitle-search-match.png")
        gui.SendMessage(gui.GetDlgItem(tool, CUE_QUERY), c.WM_SETTEXT, 0, "missing words")
        wait(lambda: gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 0, "no match")
        assert not gui.IsWindowEnabled(copy)
        report["subtitle_search"] = {"listed": 3, "query": "CAFE", "matches": 1,
                                     "clock_after_jump": clock, "no_match_rows": 0,
                                     "delayed_row": delayed}
    finally:
        fio.close()


def filtered_queue(exe, profile, clip, second, report):
    fio = Fio(exe, profile, [clip, second])
    try:
        wait(lambda: "00:08" in fio.text(CLOCK), "first queue clip loaded")
        fio.command(QUEUE)
        tool = fio.tool("Play queue")
        field = gui.GetDlgItem(tool, SEARCH)
        rows = gui.GetDlgItem(tool, LIST)
        play = gui.GetDlgItem(tool, PLAY_SELECTED)
        remove = gui.GetDlgItem(tool, REMOVE)
        gui.SendMessage(field, c.WM_SETTEXT, 0, "missing")
        wait(lambda: not gui.IsWindowEnabled(play), "nothing to play")
        gui.SendMessage(field, c.WM_SETTEXT, 0, "second")
        wait(lambda: gui.IsWindowEnabled(play), "first match can play")
        assert gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 1
        assert gui.SendMessage(rows, c.LB_GETCURSEL, 0, 0) == -1
        assert not gui.IsWindowEnabled(remove)
        assert "00:08" in fio.text(CLOCK)
        fio.command(PLAY_SELECTED)
        wait(lambda: "00:03" in fio.text(CLOCK), "played the first match")
        gui.SendMessage(field, c.WM_SETTEXT, 0, "")
        wait(lambda: gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 2, "filter retained both files")
        report["queue_first_match"] = {"files": 2, "result": second.name}
        fio.command(CLOSE_TOOL)
    finally:
        fio.close()


def timed_notes(exe, capture_exe, profile, clip, out, report):
    fio = Fio(exe, profile, [clip])
    tool = None
    try:
        wait(lambda: "00:08" in fio.text(CLOCK), "note clip loaded")
        fio.command(GO_TO_TIME)
        tool = fio.tool("Frame Lab")
        rows = gui.GetDlgItem(tool, NOTES)
        entry = gui.GetDlgItem(tool, ENTRY)

        def move(second):
            gui.SendMessage(gui.GetDlgItem(tool, TIME), c.WM_SETTEXT, 0, str(second))
            fio.command(JUMP)
            wait(lambda: fio.text(CLOCK).startswith(f"00:{second:02d}"), "seek for note")

        move(2)
        gui.SendMessage(entry, c.WM_SETTEXT, 0, "First draft")
        move(4)
        gui.SendMessage(entry, c.WM_SETTEXT, 0, "Edited draft")
        save_png(capture(capture_exe, tool, fio.p.pid, "tool"), out / "note-draft.png")
        fio.command(NOTE)
        wait(lambda: gui.IsWindowVisible(rows) and gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 1,
             "first note visible without reopening Frame Lab")
        first = row_text(rows, 0)
        assert first.startswith("00:02.000") and "Edited draft" in first, first
        gui.SendMessage(entry, c.WM_SETTEXT, 0, "Abandoned")
        move(6)
        gui.SendMessage(entry, c.WM_SETTEXT, 0, "")
        gui.SendMessage(entry, c.WM_SETTEXT, 0, "Retimed")
        fio.command(NOTE)
        wait(lambda: gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 2, "second note saved")
        second = row_text(rows, 1)
        assert second.startswith("00:06.000") and "Retimed" in second, second
        report["timed_notes"] = [first, second]
    finally:
        if tool:
            gui.SendMessage(entry, c.WM_SETTEXT, 0, "")
            for _ in range(gui.SendMessage(rows, LB_GETCOUNT, 0, 0)):
                gui.SendMessage(rows, LB_SETCURSEL, 0, 0)
                gui.SendMessage(fio.h, c.WM_COMMAND, NOTES_DEL, 0)
            fio.command(CLOSE_TOOL)
        fio.close()


def embedded_search(exe, capture_exe, ffmpeg, out, report):
    """Exercise track changes, search and the decoded frame at each jump."""
    from PIL import Image

    results = report["embedded_subtitles"] = {}
    with tempfile.TemporaryDirectory(prefix="fio-qa-embedded-") as profile:
        # There must be no sidecar anywhere in the movie directory.
        folder = Path(profile) / "movies"
        folder.mkdir()
        english = Path(profile) / "english.srt"
        spanish = Path(profile) / "spanish.srt"
        english.write_text(SRT, encoding="utf-8")
        spanish.write_text("1\n00:00:02,000 --> 00:00:03,000\nLuna\n\n"
                           "2\n00:00:06,000 --> 00:00:07,000\nUna canción\n", encoding="utf-8")
        mkv, mp4 = folder / "dual.mkv", folder / "dual.mp4"
        # Only the first frame of each target cue has its marker color.
        pattern = ("color=c=blue:s=640x360:r=25:d=8,"
                   "drawbox=color=red:t=fill:enable='eq(n,100)',"
                   "drawbox=color=lime:t=fill:enable='eq(n,150)'")
        run = [ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error"]
        subprocess.run(run + [
            "-f", "lavfi", "-i", pattern, "-i", english, "-i", spanish,
            "-map", "0:v", "-map", "1:s", "-map", "2:s",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:s:0", "srt", "-c:s:1", "ass",
            "-metadata:s:s:0", "language=eng", "-metadata:s:s:1", "language=spa",
            "-disposition:s:0", "default", "-disposition:s:1", "0", mkv], check=True)
        subprocess.run(run + ["-i", mkv, "-map", "0", "-c:v", "copy", "-c:s", "mov_text", mp4],
                       check=True)

        exports = Path(profile) / "Fio Exports"
        for clip in (mkv, mp4):
            fio = Fio(exe, profile, [clip])
            try:
                wait(lambda: "00:08" in fio.text(CLOCK), f"load {clip.name}")
                fio.command(SUB_SEARCH)
                tool = fio.tool("Subtitle search")
                rows = gui.GetDlgItem(tool, CUE_ROWS)
                field = gui.GetDlgItem(tool, CUE_QUERY)
                seen = results[clip.name] = []
                for track, count, query, second in [(0, 3, "CAFE", 4), (1, 2, "CANCION", 6)]:
                    label = f"{clip.name} track {track + 1}"
                    gui.SendMessage(field, c.WM_SETTEXT, 0, "")
                    fio.command(CAP + track)
                    wait(lambda: gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == count, label)
                    gui.SendMessage(field, c.WM_SETTEXT, 0, query)
                    wait(lambda: gui.SendMessage(rows, LB_GETCOUNT, 0, 0) == 1, f"{label} match")
                    before = set(exports.glob("Frame-*.png"))
                    fio.command(CUE_GO)
                    # A screenshot requested immediately after jumping must
                    # wait for the new picture even when the clock moves first.
                    fio.command(SCREENSHOT)
                    wait(lambda: fio.text(CLOCK).startswith(f"00:{second:02d}"), f"{label} jump")
                    def displayed():
                        w, h, bgra = capture(capture_exe, fio.h, fio.p.pid)
                        pos = ((h // 2) * w + w // 2) * 4
                        b, g, r = bgra[pos:pos + 3]
                        # Display color management can mix channels. Require a
                        # dominant marker here and exact source colors below.
                        channel = (r, g)[track]
                        return channel > 180 and channel - max((g, r)[track], b) > 90

                    wait(displayed, f"{label} marker on screen")
                    shot = wait(lambda: next((p for p in exports.glob("Frame-*.png")
                                              if p not in before), None), f"{label} snapshot")
                    wait(lambda: _size(shot), f"{label} snapshot written")
                    with Image.open(shot) as frame:
                        rgb = frame.convert("RGB").getpixel((320, 180))
                        frame.save(out / f"embedded-{clip.suffix[1:]}-{second}s.png")
                    assert rgb[track] > 200 and max(rgb[1 - track], rgb[2]) < 50, (label, rgb)
                    seen.append({"track": track + 1, "query": query, "second": second, "rgb": rgb})
            finally:
                fio.close()


def crop(exe, capture_exe, profile, clip, out, report):
    fio = Fio(exe, profile, [clip])
    try:
        wait(lambda: "00:08" in fio.text(CLOCK), "clip loaded")
        time.sleep(0.6)
        before = lit_span(capture(capture_exe, fio.h, fio.p.pid))
        fio.command(CROP_WINDOW)
        tool = fio.tool("Crop black bars")
        assert not gui.IsWindowEnabled(gui.GetDlgItem(tool, CROP_APPLY))
        fio.command(CROP_DETECT)
        wait(lambda: gui.IsWindowEnabled(gui.GetDlgItem(tool, CROP_APPLY)), "crop proposal")
        time.sleep(0.3)
        save_png(capture(capture_exe, tool, fio.p.pid, "tool"), out / "crop-proposal.png")
        fio.command(CROP_APPLY)
        wait(lambda: gui.IsWindowEnabled(gui.GetDlgItem(tool, CROP_RESET)), "crop applied")
        time.sleep(0.6)
        player = capture(capture_exe, fio.h, fio.p.pid)
        save_png(player, out / "crop-applied-player.png")
        cropped = lit_span(player)
        tool_image = capture(capture_exe, tool, fio.p.pid, "tool")
        save_png(tool_image, out / "crop-applied-tool.png")
        caption = gui.GetWindowText(tool)
        # A snapshot (Ctrl+S) records what is shown: the cropped picture.
        exports = Path(profile) / "Fio Exports"
        fio.command(SCREENSHOT)
        shot = wait(lambda: next(exports.glob("Frame-*.png"), None) if exports.exists() else None,
                    "cropped snapshot")
        snapshot = wait(lambda: _size(shot), "snapshot written")
        fio.command(CROP_RESET)
        wait(lambda: not gui.IsWindowEnabled(gui.GetDlgItem(tool, CROP_RESET)), "crop reset")
        time.sleep(0.6)
        after = lit_span(capture(capture_exe, fio.h, fio.p.pid))
        ratio = lambda s: s[0] / max(1, s[1])
        report["crop"] = {"before": before, "cropped": cropped, "reset": after,
                          "ratios": [round(ratio(s), 3) for s in (before, cropped, after)],
                          "tool_capture": tool_image[:2], "accessible_caption": caption,
                          "snapshot_size": snapshot}
        assert snapshot == (1280, 536), report["crop"]
        assert "1280 × 536" in caption and "applied" in caption, caption
        # The picture keeps its 2.39:1 shape, grows once bars are cropped,
        # and Reset returns to the original presentation.
        for span in (before, cropped, after):
            assert abs(ratio(span) - 1280 / 536) < 0.08, report["crop"]
        assert cropped[0] > before[0] * 1.03 or cropped[1] > before[1] * 1.03, report["crop"]
        assert abs(after[0] - before[0]) <= 3 and abs(after[1] - before[1]) <= 3, report["crop"]
    finally:
        fio.close()


def scopes(exe, capture_exe, profile, clip, out, report):
    """Scopes keep sampling while playing (recycled frame buffers)."""
    fio = Fio(exe, profile, [clip], paused=False)
    try:
        wait(lambda: "00:08" in fio.text(CLOCK), "clip loaded")
        fio.command(SCOPES_WINDOW)
        tool = fio.tool("Video scopes")
        time.sleep(4)
        image = capture(capture_exe, tool, fio.p.pid, "tool")
        save_png(image, out / "scopes-playing.png")
        w, h, data = image
        # The waveform/vector plots light up from the picture's colour.
        lit = sum(1 for i in range(0, len(data), 4 * 17) if data[i + 1] > 150)
        assert fio.p.poll() is None
        report["scopes"] = {"capture": [w, h], "lit_samples": lit}
        assert lit > 50, report["scopes"]
    finally:
        fio.close()


def sleep_timer(exe, capture_exe, profile, clip, second, out, report):
    # Control: without the timer the queue advances to the second file.
    fio = Fio(exe, profile, [clip, second], paused=False)
    try:
        wait(lambda: "Fio QA second" in gui.GetWindowText(fio.h), "auto-advance", timeout=20)
    finally:
        fio.close()
    fio = Fio(exe, profile, [clip, second])
    try:
        wait(lambda: "00:08" in fio.text(CLOCK), "clip loaded")
        badge = gui.GetDlgItem(fio.h, SLEEP_BADGE)
        fio.command(SLEEP_FIRST_PRESET)
        armed = wait(lambda: gui.IsWindowVisible(badge) and gui.GetWindowText(badge), "badge")
        assert armed == "Cancel sleep timer · pauses in 15 min", armed
        time.sleep(0.4)
        save_png(capture(capture_exe, fio.h, fio.p.pid), out / "sleep-badge-player.png")
        fio.command(SLEEP_BADGE)
        wait(lambda: not gui.IsWindowVisible(badge), "badge cancel")
        fio.command(SLEEP_END)
        at_end = wait(lambda: gui.IsWindowVisible(badge) and gui.GetWindowText(badge), "end badge")
        fio.command(PLAY)
        wait(lambda: not gui.IsWindowVisible(badge), "timer consumed at end", timeout=20)
        time.sleep(1.5)
        title = gui.GetWindowText(fio.h)
        assert "Fio QA letterbox" in title, title
        report["sleep"] = {"timed_badge": armed, "end_badge": at_end, "control_advanced": True,
                           "title_after_end": title, "play_label": fio.text(PLAY)}
    finally:
        fio.close()


def resume(exe, ffmpeg, root, report):
    """Saved positions resume only on the identical file, on both the
    startup and the queue path. Uses its own throwaway (non-private) profile."""
    clip = root / "Fio QA resume.mp4"
    subprocess.run([ffmpeg, "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                    "testsrc2=s=320x180:r=25:d=40", "-c:v", "libx264", "-pix_fmt", "yuv420p",
                    str(clip)], check=True)
    other = root / "Fio QA second.mp4"
    seen = {}
    with tempfile.TemporaryDirectory(prefix="fio-qa-resume-") as profile:
        fio = Fio(exe, profile, [clip], private=False)
        try:
            wait(lambda: "00:40" in fio.text(CLOCK), "resume clip loaded")
            for _ in range(4):
                gui.PostMessage(fio.h, c.WM_KEYDOWN, c.VK_RIGHT, 1)
                gui.PostMessage(fio.h, c.WM_KEYUP, c.VK_RIGHT, 0xC0000001)
                time.sleep(0.25)
            wait(lambda: fio.text(CLOCK).startswith("00:20"), "seeked to 20 s")
        finally:
            fio.close()
        for route, files in (("startup", [clip]), ("queue", [clip, other])):
            fio = Fio(exe, profile, files, private=False)
            try:
                seen[route] = wait(lambda: (t := fio.text(CLOCK)).startswith("00:20") and t,
                                   f"resumed via {route}")
            finally:
                fio.close()
        # New bytes at the same path: the old time must not be applied.
        with clip.open("ab") as f:
            f.write(b"\0" * 64)
        for route, files in (("startup_changed", [clip]), ("queue_changed", [clip, other])):
            fio = Fio(exe, profile, files, private=False)
            try:
                wait(lambda: "00:40" in fio.text(CLOCK), "changed clip loaded")
                time.sleep(1.0)
                seen[route] = fio.text(CLOCK)
                assert seen[route].startswith("00:00"), seen
            finally:
                fio.close()
    report["resume"] = seen


def jump_to_time(exe, profile, clip, report):
    """G always edits the time. Only the fullscreen clock toggles remaining time."""
    def press(h, key):
        gui.PostMessage(h, c.WM_KEYDOWN, key, 1)
        gui.PostMessage(h, c.WM_KEYUP, key, 0xC0000001)

    fio = Fio(exe, profile, [clip])
    try:
        wait(lambda: "00:08" in fio.text(CLOCK), "clip loaded")
        for second in (2, 4):
            if second == 4:
                press(fio.h, c.VK_F11)
                wait(lambda: gui.GetWindowLong(fio.h, c.GWL_STYLE) & c.WS_POPUP, "fullscreen")
            press(fio.h, ord("G"))
            tool = fio.tool("Frame Lab")
            field = gui.GetDlgItem(tool, 203)  # TIME
            wait(lambda: gui.IsWindowVisible(field) and gui.IsWindowEnabled(field), "time edit")
            gui.SendMessage(field, c.WM_SETTEXT, 0, str(second))
            press(field, c.VK_RETURN)
            wait(lambda: fio.text(CLOCK).startswith(f"00:{second:02d}"), "time jump")
            press(tool, c.VK_ESCAPE)
            wait(lambda: not gui.IsWindowVisible(tool), "close Frame Lab")
        fio.command(CLOCK)
        wait(lambda: fio.text(CLOCK).startswith("-"), "remaining time")
        assert not windows(fio.p.pid, "Fio.Tools.1")
        report["jump_to_time"] = {"windowed": 2, "fullscreen": 4, "clock_toggled": True}
    finally:
        fio.close()


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--exe", type=Path, required=True)
    a.add_argument("--capture", type=Path, required=True)
    a.add_argument("--ffmpeg", type=Path, required=True)
    a.add_argument("--out", type=Path, required=True)
    args = a.parse_args()
    clip, second = fixtures(args.ffmpeg, args.out / "fixtures")
    report = {"exe": str(args.exe.name)}
    embedded_search(args.exe, args.capture, args.ffmpeg, args.out, report)
    with tempfile.TemporaryDirectory(prefix="fio-qa-profile-") as profile:
        subtitle_search(args.exe, args.capture, profile, clip, args.out, report)
        timed_notes(args.exe, args.capture, profile, clip, args.out, report)
        filtered_queue(args.exe, profile, clip, second, report)
        crop(args.exe, args.capture, profile, clip, args.out, report)
        scopes(args.exe, args.capture, profile, clip, args.out, report)
        jump_to_time(args.exe, profile, clip, report)
        sleep_timer(args.exe, args.capture, profile, clip, second, args.out, report)
        # Private runs may only leave compiled shader and GPU driver caches,
        # plus the snapshot this test explicitly exported.
        written = sorted(str(p.relative_to(profile)) for p in Path(profile).rglob("*")
                         if p.is_file() and "ShaderCache" not in p.parts
                         and "Fio Exports" not in p.parts
                         and "NVIDIA" not in p.parts and "AMD" not in p.parts
                         and "Intel" not in p.parts)
    report["private_profile_files"] = written
    assert not written, written
    resume(args.exe, args.ffmpeg, args.out / "fixtures", report)
    text = json.dumps(report, indent=2, ensure_ascii=False)
    (args.out / "viewing-tools.json").write_text(text + "\n", encoding="utf-8")
    print(text.encode("ascii", "backslashreplace").decode())


if __name__ == "__main__":
    main()

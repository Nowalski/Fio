"""Windows-only real menu, z-order and decoded-frame regression.

Targets only tested Fio processes and one throwaway overlap window. No global
input, desktop capture, installed app, user profile or personal media.
Use a synthetic numbered >=10 s video and its exact latency fixture token.
"""
import argparse
import ctypes as ct
from ctypes import wintypes as w
import json
import os
import queue
from pathlib import Path
import struct
import subprocess
import tempfile
import time
import wave

from PIL import Image
import win32api
import win32con as c
import win32gui as gui
import win32process as winproc

from round1_benchmark import Observer, QPC, digest, locate, wait

U = ct.windll.user32
FLAGS = c.SWP_NOACTIVATE | c.SWP_NOOWNERZORDER
ROW = 424
U.SetProcessDpiAwarenessContext(ct.c_void_p(-4))
U.GetAncestor.argtypes = (w.HWND, w.UINT)
U.GetAncestor.restype = w.HWND


class MenuInfo(ct.Structure):
    _fields_ = [("size", w.DWORD), ("rect", w.RECT), ("menu", w.HMENU),
                ("sub", w.HWND), ("focus", w.DWORD)]


def menu_info(hwnd, item=0):
    info = MenuInfo()
    info.size = ct.sizeof(info)
    return info if U.GetMenuBarInfo(ct.c_void_p(hwnd), -4, item, ct.byref(info)) else None


def key(hwnd, vk):
    gui.PostMessage(hwnd, c.WM_KEYDOWN, vk, 1)
    gui.PostMessage(hwnd, c.WM_KEYUP, vk, 0xC0000001)


def style(hwnd):
    return gui.GetWindowLong(hwnd, c.GWL_STYLE)


def topmost(hwnd):
    return bool(gui.GetWindowLong(hwnd, c.GWL_EXSTYLE) & c.WS_EX_TOPMOST)


def fullscreen(hwnd):
    return bool(style(hwnd) & c.WS_POPUP)


def window(pid, cls, owner=None):
    matches = []

    def each(hwnd, _):
        if (winproc.GetWindowThreadProcessId(hwnd)[1] == pid and
                gui.IsWindowVisible(hwnd) and gui.GetClassName(hwnd) == cls and
                (owner is None or gui.GetWindow(hwnd, c.GW_OWNER) == owner)):
            matches.append(hwnd)

    gui.EnumWindows(each, None)
    return matches[-1] if matches else 0


class Player:
    def __init__(self, executable, profile, files):
        self.started = QPC()
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = c.SW_SHOWNOACTIVATE
        self.proc = subprocess.Popen([str(executable), "--private", "--pause", "--mute",
                                      *map(str, files)], cwd=profile, startupinfo=startup,
            env=dict(os.environ, USERPROFILE=str(profile), LOCALAPPDATA=str(profile)))
        self.h = 0

    def __enter__(self):
        try:
            self.h = wait(lambda: locate(self.proc.pid), "visible Fio player")
        except BaseException:
            self.proc.kill()
            self.proc.wait()
            raise
        return self

    def __exit__(self, *exc):
        if self.proc.poll() is None:
            gui.PostMessage(self.h, c.WM_CANCELMODE, 0, 0)
            gui.PostMessage(self.h, c.WM_CLOSE, 0, 0)
            try:
                self.proc.wait(timeout=7)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
                raise
        assert self.proc.returncode == 0

    def command(self, action):
        gui.PostMessage(self.h, c.WM_COMMAND, action, 0)

    def menu(self, route):
        if route == "more":
            gui.SendMessage(gui.GetDlgItem(self.h, 104), c.BM_CLICK, 0, 0)
        elif route == "keyboard":
            key(self.h, 0x5D)  # the standard Windows context-menu key
        else:
            _, _, width, height = gui.GetClientRect(self.h)
            gui.PostMessage(self.h, c.WM_RBUTTONUP, 0, width // 2 | ((height // 2) << 16))
        hwnd = wait(lambda: window(self.proc.pid, "#32768"), "native Fio menu")
        handle = wait(lambda: menu_info(hwnd), "native Fio menu handle").menu
        index = next((i for i in range(gui.GetMenuItemCount(handle))
                      if gui.GetMenuItemID(handle, i) == ROW), None)
        if index is None:
            return hwnd, None
        label = ct.create_unicode_buffer(80)
        U.GetMenuStringW(ct.c_void_p(handle), index, label, len(label), c.MF_BYPOSITION)
        flags = gui.GetMenuState(handle, index, c.MF_BYPOSITION)
        return hwnd, {"index": index, "label": label.value,
                      "checked": bool(flags & c.MF_CHECKED),
                      "enabled": not bool(flags & (c.MF_GRAYED | c.MF_DISABLED))}

    def dismiss(self, menu):
        key(menu, c.VK_ESCAPE)
        wait(lambda: not window(self.proc.pid, "#32768"), "menu closed")

    def choose(self, menu, row):
        assert row["enabled"]
        def focused():
            n = row["index"] + 1
            info = menu_info(menu, n)
            return info is not None and bool(info.focus & 2)
        for _ in range(50):
            if focused():
                break
            key(menu, c.VK_DOWN)
            time.sleep(.025)
        assert focused(), row
        foreground = gui.GetForegroundWindow()
        key(menu, c.VK_RETURN)
        wait(lambda: not window(self.proc.pid, "#32768"), "menu selected")
        return foreground == gui.GetForegroundWindow()


def ordinary_window(player):
    x, y, _, _ = gui.GetWindowRect(player)
    cls = gui.WNDCLASS()
    cls.hInstance = win32api.GetModuleHandle(None)
    cls.lpszClassName = "FioNativeOverlapQA"+str(os.getpid())
    cls.lpfnWndProc = gui.DefWindowProc
    cls.hbrBackground = c.COLOR_WINDOW+1
    gui.RegisterClass(cls)
    h = gui.CreateWindowEx(0, cls.lpszClassName, "Fio QA overlap",
                           c.WS_OVERLAPPEDWINDOW,
                           x+90, y+155, 220, 180, 0, 0, cls.hInstance, None)
    gui.ShowWindow(h, c.SW_SHOWNOACTIVATE)
    return h, (x+145, y+215)


def overlap_top(point):
    return U.GetAncestor(gui.WindowFromPoint(point), 2)  # GA_ROOT


def raise_ordinary(h):
    gui.SetWindowPos(h, c.HWND_TOP, 0, 0, 0, 0, FLAGS | c.SWP_NOMOVE | c.SWP_NOSIZE)


def menu_evidence(cap, menu, pid, destination):
    if cap is None:
        return
    raw = subprocess.check_output([str(cap), str(menu), str(pid), "menu"], timeout=6)
    width, height = struct.unpack_from("<II", raw)
    Image.frombuffer("RGB", (width, height), raw[8:], "raw", "BGRX", 0, 1).save(destination)


def stop_capture(obs):
    # Do not leave a fixed-size WGC frame pool open across a resize.
    obs.send("stop")
    obs.barrier("stopped")


def watch_capture(obs, pid):
    obs.send(f"watch {pid}")
    obs.barrier("watching")


def moving(obs, token):
    start = QPC()
    end = time.monotonic()+1.1
    markers = []
    while time.monotonic()<end:
        try:
            event = obs.q.get(timeout=max(.003,end-time.monotonic()))
        except queue.Empty:
            break
        if event.startswith("error"):
            raise AssertionError(event)
        if event.startswith("frame "):
            _, ticks, identity, index = event.split()
            if int(identity) == token and int(ticks)*100 >= start:
                markers.append(int(index))
    assert len(markers) > 6 and all(a < b for a,b in zip(markers,markers[1:])), markers
    return {"first": markers[0], "last": markers[-1], "count": len(markers)}


def main(args):
    args.output.mkdir(parents=True, exist_ok=True)
    result = {"exe_sha256": digest(args.candidate),
              "baseline_exe_sha256": digest(args.baseline), "fixture_sha256": digest(args.video),
              "observer_sha256": digest(args.observer), "fixture_token": args.token}
    with tempfile.TemporaryDirectory(prefix="fio-window-pin-") as tmp:
        tmp = Path(tmp)
        with Player(args.baseline, tmp, [args.video]) as baseline:
            wait(lambda: gui.IsWindowEnabled(gui.GetDlgItem(baseline.h, 109)), "baseline file loaded")
            m,row = baseline.menu("context")
            assert row is None and not topmost(baseline.h)
            baseline.dismiss(m)
            result["baseline_context_missing_pin"] = True
            print("baseline: context has no pin",flush=True)

        audio = tmp/"Fio compact audio test.wav"
        with wave.open(str(audio), "wb") as wav:
            wav.setparams((1,2,8000,0,"NONE","not compressed"))
            wav.writeframes(b"\x00\x00"*8000*10)
        obs = Observer(args.observer)
        try:
            with Player(args.candidate, tmp, [args.video,audio]) as p:
                obs.send(f"watch {p.proc.pid}")
                obs.marker(p.started, args.token, 0)
                stop_capture(obs)
                assert not topmost(p.h)
                primary = winproc.GetWindowThreadProcessId(p.h)[1]
                assert primary == p.proc.pid
                gui.SetWindowPos(p.h,c.HWND_TOP,100,100,1048,680,FLAGS)
                before = gui.GetWindowRect(p.h)
                other, point = ordinary_window(p.h)
                try:
                    assert not topmost(other)
                    raise_ordinary(other)
                    wait(lambda: overlap_top(point) == other, "normal window initially covers Fio")
                    m,row = p.menu("context")
                    assert row["label"] == "Keep on top" and row["enabled"] and not row["checked"],row
                    result["menu_does_not_activate"] = p.choose(m,row)
                    wait(lambda: topmost(p.h) and overlap_top(point) == p.h, "pin changes actual overlap order")
                    assert gui.GetWindowRect(p.h) == before
                    assert not topmost(other)
                    print("candidate: menu pins only Fio and changes real overlap",flush=True)
                    m,row = p.menu("more")
                    assert row["checked"] and row["enabled"],row
                    menu_evidence(args.menu_capture,m,p.proc.pid,args.output/"Fio-Keep-on-Top.png")
                    p.dismiss(m)
                    p.command(102)
                    h = wait(lambda: window(p.proc.pid,"Fio.Tools.1",p.h), "pinned owned Queue")
                    assert topmost(h)
                    gui.PostMessage(h,c.WM_CLOSE,0,0)
                    wait(lambda: not window(p.proc.pid,"Fio.Tools.1",p.h), "Queue closed")

                    watch_capture(obs,p.proc.pid)
                    p.command(109)
                    result["pinned_motion"] = moving(obs,args.token)
                    stop_capture(obs)
                    key(p.h,c.VK_F11)
                    wait(lambda:fullscreen(p.h) and not topmost(p.h), "fullscreen demotes pin")
                    # Fullscreen posts follow-up layout/z-order messages.
                    # Let those finish, then raise only our ordinary QA window.
                    time.sleep(.22)
                    def normal_can_cover():
                        raise_ordinary(other)
                        return overlap_top(point)==other
                    wait(normal_can_cover, "other window can cover fullscreen", timeout=2, interval=.08)
                    m,row = p.menu("keyboard")
                    assert row["checked"] and not row["enabled"],row
                    p.dismiss(m)
                    watch_capture(obs,p.proc.pid)
                    result["fullscreen_motion"] = moving(obs,args.token)
                    stop_capture(obs)
                    key(p.h,c.VK_ESCAPE)
                    wait(lambda:not fullscreen(p.h) and topmost(p.h), "Escape restores pin")
                    assert gui.GetWindowRect(p.h)==before
                    assert overlap_top(point)==p.h
                    watch_capture(obs,p.proc.pid)
                    result["after_fullscreen_motion"] = moving(obs,args.token)
                    print("candidate: fullscreen demoted; Escape restored pin and picture still advances",flush=True)
                    assert (result["pinned_motion"]["last"] < result["fullscreen_motion"]["first"]
                        < result["after_fullscreen_motion"]["first"])
                    stop_capture(obs)
                    gui.ShowWindow(p.h,c.SW_SHOWMINNOACTIVE)
                    wait(lambda:gui.IsIconic(p.h),"pinned minimize")
                    gui.ShowWindow(p.h,c.SW_SHOWNOACTIVATE)
                    wait(lambda:not gui.IsIconic(p.h) and topmost(p.h),"pin survives restore")
                    p.command(111)
                    wait(lambda:"compact audio test" in gui.GetWindowText(p.h)
                         and gui.GetClientRect(p.h)[2]<624, "move into compact audio")
                    assert topmost(p.h)
                    m,row=p.menu("more")
                    assert row["checked"] and row["enabled"]
                    p.choose(m,row)
                    wait(lambda:not topmost(p.h),"compact disables pin")
                    m,row=p.menu("more")
                    assert row["enabled"] and not row["checked"]
                    p.choose(m,row)
                    wait(lambda:topmost(p.h),"compact re-enables pin before close")
                    result["full_pin_and_restore"] = result["real_overlap"] = True
                    result["compact_minimize_ownership"] = True
                finally:
                    gui.DestroyWindow(other)
            with Player(args.candidate,tmp,[]) as welcome:
                assert not topmost(welcome.h)
                m,row=welcome.menu("more")
                assert row["enabled"] and not row["checked"]
                welcome.dismiss(m)
                result["new_window_off"] = True
            assert result["menu_does_not_activate"]
        finally:
            obs.close()
    assert digest(args.video)==result["fixture_sha256"]
    (args.output/"native-proof.json").write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(result,indent=2),flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ("candidate","baseline","video","observer","output","menu-capture"):
        parser.add_argument("--"+name,type=lambda s: Path(s).resolve(),required=name!="menu-capture")
    parser.add_argument("--token",type=int,required=True)
    main(parser.parse_args())


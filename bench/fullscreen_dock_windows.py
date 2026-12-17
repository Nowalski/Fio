"""Native fullscreen dock lifecycle; sends input only to isolated Fio."""
from window_pin_windows import Player, Path, gui, c, wait, window, key, tempfile, time
import json, sys

def run(exe, expected):
    with tempfile.TemporaryDirectory() as d:
        with Player(exe,Path(d),[Path('../latency/avc-1080p60.mp4').resolve()]) as p:
            wait(lambda: "avc-1080p60" in gui.GetWindowText(p.h), "media load")
            wait(lambda:gui.IsWindowEnabled(gui.GetDlgItem(p.h,117)), "fullscreen enabled")
            gui.SendMessage(p.h,c.WM_COMMAND,117,0)
            wait(lambda:gui.GetWindowLong(p.h,c.GWL_STYLE)&c.WS_POPUP,'fullscreen')
            dock=gui.FindWindowEx(p.h,0,'Fio.FullscreenTransport.1',None)
            shown=lambda:gui.IsWindowVisible(dock)
            key(p.h,c.VK_TAB)
            wait(shown,'Tab reveals dock')
            time.sleep(3.15)
            assert shown(),'keyboard focus should keep dock open'
            p.command(399)
            tool=wait(lambda:window(p.proc.pid,'Fio.Tools.1',p.h),'Scopes tool')
            key(tool,c.VK_TAB)
            time.sleep(3.35)
            assert bool(shown()) == expected, (exe,shown())
            key(tool,c.VK_ESCAPE)
            wait(lambda:not window(p.proc.pid,'Fio.Tools.1',p.h),'Scopes closes')
            gui.PostMessage(p.h,c.WM_MOUSEMOVE,0,500 | (400<<16))
            wait(shown,'mouse reveals dock')
            wait(lambda:not shown(),'mouse idle hides dock')
            key(p.h,c.VK_ESCAPE)
            wait(lambda:not gui.GetWindowLong(p.h,c.GWL_STYLE)&c.WS_POPUP,'Escape exits fullscreen')
            assert not shown()
            return {'scope_open_dock_visible_after_idle':expected,'tab_pinned':True,
                    'mouse_reveal_and_idle':True,'escape_exit':True}

if __name__=='__main__':
    print(json.dumps({label:run(Path(exe).resolve(),label=='baseline')
                       for label,exe in zip(('baseline','fixed'),sys.argv[1:],strict=True)}))






"""Check that assigned Ctrl+wheel outside the picture cannot change volume."""
from window_pin_windows import Player, Path, gui, c, wait, window, key, tempfile, time
import json, sys

def run(exe):
    with tempfile.TemporaryDirectory() as d:
        with Player(exe,Path(d),[Path('../fixtures/vfr-b.mp4').resolve()]) as p:
            wait(lambda:'vfr-b' in gui.GetWindowText(p.h),'loaded VFR')
            def volume():
                gui.SendMessage(p.h,c.WM_COMMAND,371,0)
                h=wait(lambda:window(p.proc.pid,'Fio.Tools.1',p.h),'Sound')
                level=gui.SendMessage(gui.GetDlgItem(h,209),c.WM_USER,0,0)
                key(h,c.VK_ESCAPE)
                wait(lambda:not window(p.proc.pid,'Fio.Tools.1',p.h),'Sound closed')
                return level
            before=volume()
            x,y=gui.ClientToScreen(p.h,(175,20))
            gui.SendMessage(p.h,c.WM_MOUSEWHEEL,(((-120)&0xffff)<<16)|8,
                            (x&0xffff)|((y&0xffff)<<16))
            return [before,volume()]

if __name__=='__main__':
    baseline,fixed=[run(Path(arg).resolve()) for arg in sys.argv[1:]]
    assert baseline[1]==baseline[0]-3 and fixed[1]==fixed[0],(baseline,fixed)
    print(json.dumps({'previous_volume':baseline,'fixed_volume':fixed}))

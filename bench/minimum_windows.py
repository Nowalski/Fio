from window_pin_windows import *
from window_pin_windows import U
import sys
class MMI(ct.Structure):
    _fields_=[(n,w.POINT) for n in ('reserved','max','pos','min','maxtrack')]
def shrink(hwnd):
    m=MMI()
    gui.SendMessage(hwnd,0x24,0,ct.addressof(m))
    x,y,_,_=gui.GetWindowRect(hwnd)
    gui.SetWindowPos(hwnd,0,x,y,m.min.x,m.min.y, FLAGS|c.SWP_NOZORDER)
    time.sleep(.20)
    return list(gui.GetClientRect(hwnd))[2:]
def bounds(hwnd):
    bad=[]
    _,_,width,height=gui.GetClientRect(hwnd)
    def child(ch,_):
        if gui.GetParent(ch)!=hwnd or not gui.IsWindowVisible(ch): return
        x,y,r,b=gui.GetWindowRect(ch)
        a,d=gui.ScreenToClient(hwnd,(x,y))
        e,f=gui.ScreenToClient(hwnd,(r,b))
        if a<0 or d<0 or e>width or f>height:
            bad.append([gui.GetDlgCtrlID(ch), gui.GetWindowText(ch), [a,d,e,f]])
    gui.EnumChildWindows(hwnd,child,None)
    return bad
exe=Path(sys.argv[1]).resolve()
vid=Path('../latency/avc-1080p60.mp4').resolve()
out={}
with tempfile.TemporaryDirectory() as d:
    profile=Path(d)
    with wave.open(str(profile/'tone.wav'),'wb') as a:
        a.setparams((1,2,8000,0,'NONE','not compressed'));a.writeframes(bytes(160000))
    for name, path in [('normal',vid),('audio',profile/'tone.wav')]:
        with Player(exe,profile,[path]) as p:
            time.sleep(.85)
            out[name]={'size':shrink(p.h),'out_of_bounds':bounds(p.h),'menus':{}}
            for route in ('more','picture','keyboard'):
                h,row=p.menu(route)
                m=menu_info(h)
                out[name]['menus'][route]={'rows':gui.GetMenuItemCount(m.menu),'pin':row,'rect':gui.GetWindowRect(h)}
                p.dismiss(h)
            for cmd in (134,371,373,385):
                p.command(cmd)
                tool=wait(lambda:window(p.proc.pid,'Fio.Tools.1',p.h),'owned tool')
                out[name][cmd]={'size':shrink(tool),'out_of_bounds':bounds(tool)}
                key(tool,c.VK_ESCAPE)
                wait(lambda:not window(p.proc.pid,'Fio.Tools.1',p.h),'Escape closed owned tool')
    for name, result in out.items():
        assert not result["out_of_bounds"], (name, result)
        assert result["size"] == ([648, 481] if name == "normal" else [422, 210]), result
        assert all(m["rows"] and m["pin"]["enabled"] for m in result["menus"].values()), result
        for command in (134, 371, 373, 385):
            assert not result[command]["out_of_bounds"], (name, command, result)
    print(json.dumps(out), flush=True)


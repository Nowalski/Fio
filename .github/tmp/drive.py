import base64, ctypes, io, subprocess, sys, time
import win32api, win32con, win32gui, win32process
from PIL import ImageGrab
exe, clip = sys.argv[1], sys.argv[2]
steps = [s.split('=') for s in sys.argv[3].split(',')]
p = subprocess.Popen([exe, '--private', '--mute', clip])
time.sleep(8)
def main_window():
    found = []
    def cb(h, _):
        if win32gui.IsWindowVisible(h) and win32process.GetWindowThreadProcessId(h)[1] == p.pid and win32gui.GetParent(h) == 0:
            found.append((h, win32gui.GetWindowText(h), win32gui.GetClassName(h)))
        return True
    win32gui.EnumWindows(cb, None)
    return found
wins = main_window()
print('WINDOWS', wins, flush=True)
main = [w for w in wins if 'Fio' in w[1]][-1][0] if wins else None
def shot(name):
    img = ImageGrab.grab()
    buf = io.BytesIO(); img.save(buf, 'PNG', optimize=True)
    print(f'SHOT {name} ' + base64.b64encode(buf.getvalue()).decode(), flush=True)
try:
    win32gui.SetForegroundWindow(main)
except Exception as e:
    print('fg', e)
for name, cmd in steps:
    if cmd.startswith('key:'):
        vk = int(cmd[4:], 16)
        win32api.keybd_event(vk, 0, 0, 0); win32api.keybd_event(vk, 0, 2, 0)
    elif cmd == 'none':
        pass
    else:
        win32gui.PostMessage(main, win32con.WM_COMMAND, int(cmd), 0)
    time.sleep(1.5)
    shot(name)
    print('NOW', main_window(), flush=True)
p.kill()

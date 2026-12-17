import ctypes as C, json, os, subprocess as S, sys, winreg as R, shutil
from pathlib import Path
sys.path.insert(0,'installer')
from msi_identity import msiproperties
sys.path.insert(0,'bench')
from window_pin_windows import Player, window, wait, gui, c, locate, Observer, QPC
q=Path(sys.argv[1]).resolve()
app=q/'Installed č Fio'
files=[next(q.glob('*'+v+'.msi')) for v in ('0.1.5','0.1.6')]
ids=[msiproperties(p) for p in files]
assert all(x['name']=='Fio Round12 QA' and x['upgrade'].upper()=='{425082CB-808D-46CC-A68E-8AFBC5BB7748}' for x in ids),ids
assert len({x['product'] for x in ids})==2
msi=C.WinDLL('msi')
def state(x):return msi.MsiQueryProductStateW(x['product'])
def run(args,label):
    line = " ".join(("INSTALLFOLDER=" + chr(34) + t[14:] + chr(34)) if t.startswith("INSTALLFOLDER=") else (chr(34) + t + chr(34)) if " " in t else t for t in [*args,"/qn","/norestart","/L*v",str(q/(label+".log"))]); S.run(chr(34)+os.path.join(os.environ["SystemRoot"],"System32","msiexec.exe")+chr(34)+" "+line,check=True,timeout=30,creationflags=S.CREATE_NO_WINDOW)
def reg(key,name):
    try:
        with R.OpenKey(R.HKEY_CURRENT_USER,key) as k:return R.QueryValueEx(k,name)
    except FileNotFoundError:return None
base='Software\\Classes\\'
assoc=base+'FioRound12QA.Media\\shell\\open\\command'
open_with=base+'.mp4\\OpenWithProgids'
choice='Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.mp4\\UserChoice'
before=(reg(choice,'ProgId'),reg(choice,'Hash'),reg(base+'.mp4',''))
assert reg(assoc,'') is None and reg(open_with,'FioRound12QA.Media') is None
media=q/'číslo clip 01.mp4'
shutil.copyfile('../latency/avc-1080p60.mp4',media)
second=q/"deuxième video 02.mp4"; shutil.copyfile("../latency/hold-avc-1080p60.mp4",second)
assert all(state(x)==-1 for x in ids)
try:
 for i,p in enumerate(files):
    run(['/i',str(p),f'INSTALLFOLDER={app}','FIO_LOCAL_QA=1'],f'install-{i}')
    assert state(ids[i])==5 and (i==0 or state(ids[0])==-1)
    assert reg(assoc,'')[0]==f'"{app / "FioPlayer.exe"}" "%1"'
    assert reg(open_with,'FioRound12QA.Media') is not None
    profile=q/'test profile'; profile.mkdir(exist_ok=True)
    with Player(app/'FioPlayer.exe',profile,[media,second]) as test:
        wait(lambda:'číslo clip 01' in gui.GetWindowText(test.h),'Unicode file loaded in player title')
        if i==1:
            obs=Observer(Path("target/release/examples/measure_fio.exe").resolve())
            try:
                obs.send(f"watch {test.proc.pid}")
                obs.marker(test.started,1,0)
            finally: obs.close()
        test.command(111)
        wait(lambda:second.stem in gui.GetWindowText(test.h),"Unicode queue next")
finally:
 for x in reversed(ids):
    if state(x)==5:run(['/x',x['product']],f'remove-{x["version"]}')
assert not (app/'FioPlayer.exe').exists() and all(state(x)==-1 for x in ids)
assert reg(assoc,'') is None and reg(open_with,'FioRound12QA.Media') is None
assert before==(reg(choice,'ProgId'),reg(choice,'Hash'),reg(base+'.mp4',''))
print(json.dumps({'install_upgrade_uninstall':True,'unicode_title_and_queue_both_versions':True,'candidate_decoded_frame_zero_WGC':True,'registered_quoted_command':True,'userchoice_unchanged':True,'identities':ids}))



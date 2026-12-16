#!/usr/bin/env python3
"""Disposable native macOS relocation experiment. Never distribute its output."""
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess as sp
import tempfile

import bundle

BREW = Path("/opt/homebrew")
CELLAR = BREW / "Cellar"
SYSTEM = ("/usr/lib/", "/System/Library/Frameworks/")
DYLIB = re.compile(r"[A-Za-z0-9+_.-]+\.dylib", re.ASCII)
LOADS = {"LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_LOAD_UPWARD_DYLIB",
         "LC_REEXPORT_DYLIB", "LC_LAZY_LOAD_DYLIB"}
LINK = {"gtk+3": ["libgtk-3.dylib", "libgdk-3.dylib"],
        "glib": ["libglib-2.0.dylib", "libgobject-2.0.dylib", "libgio-2.0.dylib"],
        "cairo": ["libcairo.dylib"],
        "pango": ["libpango-1.0.dylib", "libpangocairo-1.0.dylib"],
        "gdk-pixbuf": ["libgdk_pixbuf-2.0.dylib"]}

def need(ok, message):
    if not ok:
        raise ValueError(message)

def run(*args, timeout=45, env=None):
    return sp.check_output(list(map(str,args)), cwd=bundle.ROOT, text=True,
                           env=env, timeout=timeout).strip()

def deps(path):
    output = run("/usr/bin/otool", "-arch", "arm64", "-l", path)
    props = {"imports": [], "search": [], "id": []}
    for body in re.split(r"(?m)^Load command \d+\s*$", output)[1:]:
        label = re.search(r"(?m)^\s*cmd (LC_[A-Z0-9_]+)\s*$", body)
        if not label:
            continue
        key = label.group(1)
        cat = "imports" if key in LOADS else {"LC_RPATH":"search","LC_ID_DYLIB":"id"}.get(key)
        if cat:
            field = re.search(r"(?m)^\s*(?:name|path) (.+) \(offset \d+\)\s*$", body)
            need(field, f"Missing {key} field in {path.name}")
            props[cat].append(field.group(1))
    need(props["imports"], f"No linked libraries found in {path.name}")
    return props

def cellar(p):
    result = p.resolve(strict=True)
    need(result.is_relative_to(CELLAR) and result.is_file() and DYLIB.fullmatch(p.name),
         f"Unexpected fixture ingredient {p.name}")
    return result

def anchored(value, original):
    if value.startswith("@loader_path/"):
        return original.parent / value.removeprefix("@loader_path/")
    return Path(value) if value.startswith("/") and not value.startswith("//") else None

def resolve(ref, original, rpaths):
    if ref.startswith(SYSTEM):
        return ref
    p = anchored(ref, original)
    if p:
        return cellar(p)
    need(ref.startswith("@rpath/") and DYLIB.fullmatch(ref.removeprefix("@rpath/")), f"Unsupported fixture edge {ref}")
    name = ref.removeprefix("@rpath/")
    hits = set()
    for search in rpaths:
        root = anchored(search, original)
        if root and (root / name).is_file():
            path = root / name
            if str(path).startswith(SYSTEM):
                return str(path)
            hits.add(cellar(path))
    if not hits:
        hits = {cellar(p) for p in CELLAR.glob(f"*/*/lib/{name}")}
    if not hits and "/usr/lib/swift" in rpaths and re.fullmatch(r"libswift[\w]+\.dylib", name, re.ASCII):
        return "/usr/lib/swift/" + name  # Apple dyld shared cache; checked at launch.
    need(len(hits) == 1, f"Cannot uniquely resolve {ref} in {original.name}")
    return next(iter(hits))

def build(work):
    link = work / "link-only"
    link.mkdir()
    for formula,names in LINK.items():
        for name in names:
            p = BREW / "opt" / formula / "lib" / name
            if p.is_file():
                (link / name).symlink_to(cellar(p))
    for name in ("libgtk-3.dylib","libgdk-3.dylib","libglib-2.0.dylib","libgobject-2.0.dylib","libcairo.dylib"):
        need((link / name).is_file(),f"Missing build input {name}")
    env = dict(os.environ,FIO_MAC_PORTABLE="1",FIO_MAC_PORTABLE_LINK_LIB=str(link),
               CARGO_TARGET_DIR=str(work/"target"), MACOSX_DEPLOYMENT_TARGET="15.0")
    for key in ("FIO_NIGHTLY_BUILD","DYLD_LIBRARY_PATH","DYLD_FALLBACK_LIBRARY_PATH"):
        env.pop(key,None)
    data = run("cargo","build","--locked","--release","--target","aarch64-apple-darwin",
               "--bin","FioPlayer","--message-format=json-render-diagnostics",env=env,timeout=500)
    rows = [json.loads(row) for row in data.splitlines()]
    src, = [Path(r["executable"]) for r in rows if r.get("executable") and r["target"]["name"]=="FioPlayer"]
    receipt, = [dict(r["env"]) for r in rows if r.get("reason")=="build-script-executed"
                and "FIO_MAC_RUNTIME_KIND" in dict(r.get("env",[]))]
    need(receipt["FIO_MAC_RUNTIME_KIND"]=="portable" and "FIO_MAC_BREW" not in receipt,"Wrong Cargo variant")
    info = bundle.bundle_info("0.1.6",dict(receipt,FIO_MAC_BREW="/unused"))
    info.pop("LSEnvironment")
    info["CFBundleIdentifier"] += ".RunnerFixture"
    info["CFBundleDisplayName"] = "Fio internal runner fixture"
    return src,info

def relocate(src, app, mpv):
    fw = app/"Contents/Frameworks"
    fw.mkdir()
    main = app/"Contents/MacOS/FioPlayer"
    main.parent.mkdir()
    shutil.copy2(src,main)
    paths,names,seen = {src:main},{"libmpv.2.dylib":mpv},set()
    work = [src,mpv]
    def name(p):
        return "libmpv.2.dylib" if p==mpv else p.name
    while work:
        original=work.pop()
        if original in seen:
            continue
        seen.add(original)
        need(len(seen)<=256,"Too many fixture dependencies")
        if original not in paths:
            n = name(original)
            need(n not in names or names[n]==original,f"Conflicting library name {n}")
            names[n]=original
            paths[original]=fw/n
            shutil.copy2(original,paths[original])
        dest=paths[original]
        binary=deps(original)
        opts=[]
        for ref in sorted(set(binary["imports"])):
            child=resolve(ref,original,binary["search"])
            if isinstance(child,Path):
                new=("@loader_path/../Frameworks/" if src==original else "@loader_path/")+name(child)
                work.append(child)
            else:
                new=child
            if ref!=new:
                opts += ["-change",ref,new]
        for search in sorted(set(binary["search"])):
            opts += ["-delete_rpath",search]
        if binary["id"]:
            need(original!=src and len(binary["id"])==1,"Unexpected dylib ID")
            opts += ["-id","@loader_path/"+dest.name]
        if opts:
            run("/usr/bin/install_name_tool",*opts,dest)
        if src!=original:
            run("/usr/bin/codesign","--force","--sign","-","--timestamp=none",dest)
    for dest in paths.values():
        result=deps(dest)
        need(not result["search"],f"Leftover rpath in {dest.name}")
        for edge in result["imports"]:
            if edge.startswith(SYSTEM):
                continue
            target=anchored(edge,dest)
            need(edge.startswith("@loader_path/") and target and target.is_file() and
                 target.resolve().is_relative_to(fw.resolve()),f"External edge in {dest.name}: {edge}")
    return len(paths)-1

def clean_run(scratch,moved,fixture,clip,proof):
    sandbox='(version 1) (allow default) (deny file-read* (subpath "/opt/homebrew") (subpath "/usr/local"))'
    prefix=("/usr/bin/sandbox-exec","-p",sandbox)
    home=scratch/"empty-profile"
    home.mkdir()
    env={"PATH":"/usr/bin:/bin:/usr/sbin:/sbin","HOME":str(home),"XDG_CONFIG_HOME":str(home),
         "XDG_DATA_HOME":str(home),"XDG_DATA_DIRS":str(moved/"Contents/Resources"),
         "GSETTINGS_BACKEND":"memory","TMPDIR":str(scratch)}
    control=BREW/"opt/mpv/lib/libmpv.2.dylib"
    need(control.is_file(), "Missing original library for deny-read control")
    need(sp.run([*prefix,"/bin/test","-r",str(control)],env=env,check=False).returncode==1,
         "Isolation control: Homebrew is still readable")
    proof["homebrew_read_control_denied"] = True
    args=(*prefix,moved/"Contents/MacOS/FioPlayer")
    proof["version"]=run(*args,"--version",env=env)
    need(proof["version"]=="Fio 0.1.6","Wrong relocated version")
    print("Portable variant launched from moved bundle with Homebrew reads denied.",flush=True)
    result=json.loads(run(*args,"--probe",fixture,env=env,timeout=50))
    bundle.validate_probe(result)
    proof["probe"]=result
    print("Relocated libmpv verified exact decoded frames 76 and 77.",flush=True)
    for name,flags in (("default",[]),("software",["--software"])):
        result=json.loads(run(*args,"--private",*flags,"--smoke",clip,env=env,timeout=60))
        bundle.validate_draws(result,True)
        proof[name]=result

def main():
    need(os.environ.get("GITHUB_ACTIONS")=="true" and run("/usr/bin/uname","-m")=="arm64"
         and run("/usr/bin/sw_vers","-productVersion").split(".")[0]=="15",
         "Use the owner-scoped Apple Silicon engineering runner, not a local install.")
    root=Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
    proof={"scope":"discarded engineering fixture; no distribution/source approval/Developer ID/notarization",
           "commit":os.environ.get("GITHUB_SHA"),
           "homebrew":run(BREW/"bin/brew","list","--versions","gtk+3","mpv","ffmpeg")}
    stage="test-only fixtures"
    try:
        with tempfile.TemporaryDirectory(prefix="fio-relocation-",dir=root) as temp:
            work=Path(temp)
            fixture=work/"synthetic-cfr.mp4"
            run("python3",bundle.ROOT/"tools/desktop-fixture.py",fixture,timeout=120)
            clip=bundle.av_fixture(work,fixture)
            stage="portable Rust executable"
            src,info=build(work)
            stage="copy and relocate runtime dependencies"
            app=work/"Original Fio Fixture.app"
            contents=app/"Contents"
            resources=contents/"Resources"
            resources.mkdir(parents=True)
            (contents/"Info.plist").write_bytes(plistlib.dumps(info))
            (resources/"runtime-receipt.json").write_text(json.dumps(
                {"schema":"fio-macos-runtime-closure-v1","version":"0.1.6","architecture":"arm64",
                 "libmpv":"Contents/Frameworks/libmpv.2.dylib"})+"\n",encoding="utf-8")
            for file in ("LICENSE","THIRD_PARTY.md"):
                shutil.copy2(bundle.ROOT/file,resources/file)
            mpv=cellar(BREW/"opt/mpv/lib/libmpv.2.dylib")
            proof["relocated_dylibs"]=relocate(src,app,mpv)
            stage="ephemeral ad-hoc verification"
            run("/usr/bin/codesign","--force","--sign","-","--timestamp=none",app)
            run("/usr/bin/codesign","--verify","--deep","--strict",app)
            moved=work/"Different Folder/Fio Test Only.app"
            moved.parent.mkdir()
            app.rename(moved)
            stage="moved bundle playback with Homebrew reads denied"
            clean_run(work,moved,fixture,clip,proof)
            stage="PASSED engineering fixture (not the public installation gate)"
    finally:
        proof["last_stage"]=stage
        print(json.dumps(proof,indent=2),flush=True)
        with open(os.environ["GITHUB_STEP_SUMMARY"],"a",encoding="utf-8") as out:
            fence=chr(96)*3
            print("### Fio native relocation engineering test, no distributable",file=out)
            print(fence+"json",json.dumps(proof,indent=2),fence,sep="\n",file=out)

if __name__=="__main__":
    main()

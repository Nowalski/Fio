#!/usr/bin/env python3
"""Build a self-contained Fio.app for Apple Silicon from Homebrew's libraries.

The app carries every non-system library it loads (GTK, libmpv, FFmpeg and
their dependencies) in Contents/Frameworks, rewritten to load from the app,
plus GTK's icons and schemas, the GdkPixbuf loaders and a fontconfig setup.
It is ad-hoc signed only: not Developer ID signed and not notarized.

This must run on a native Apple Silicon Mac with the Homebrew formulas
installed (see .github/workflows/macos-preview.yml). It never installs
packages or uploads anything. standalone_check.py then plays the result with
Homebrew hidden, and source.py collects the matching sources.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile

import bundle

ROOT = Path(__file__).resolve().parents[2]
BREW = "/opt/homebrew"
TARGET = "aarch64-apple-darwin"
# The libraries FioPlayer links by name (see the #[link] blocks in src/).
LINKED = ["gtk-3", "gdk-3", "gobject-2.0", "atk-1.0", "gio-2.0", "glib-2.0", "cairo"]
SYSTEM = ("/usr/lib/", "/System/")
LOADERS = Path(BREW) / "lib/gdk-pixbuf-2.0/2.10.0/loaders.cache"
PLACEHOLDER = "@FIO_FRAMEWORKS@"


def run(*args, **kwargs):
    return subprocess.run([str(a) for a in args], cwd=ROOT, check=True, stdout=subprocess.PIPE,
                          text=True, **kwargs).stdout.strip()


def build(nightly):
    """Build FioPlayer in the portable profile, linked by name to Homebrew."""
    link = Path(tempfile.mkdtemp(prefix="fio-link-"))
    for name in LINKED:
        lib = Path(BREW) / "lib" / f"lib{name}.dylib"
        if not lib.exists():
            raise SystemExit(f"Missing {lib}; install the Homebrew formulas first.")
        (link / lib.name).symlink_to(lib.resolve())
    env = dict(os.environ, FIO_MAC_PORTABLE="1", FIO_MAC_PORTABLE_LINK_LIB=str(link))
    env.pop("FIO_NIGHTLY_BUILD", None)
    if nightly:
        env["FIO_NIGHTLY_BUILD"] = str(nightly)
    metadata = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version=1"))
    package, = [p for p in metadata["packages"] if Path(p["manifest_path"]) == ROOT / "Cargo.toml"]
    output = run("cargo", "build", "--release", "--bin", "FioPlayer", "--target", TARGET, "--locked",
                 "--message-format=json-render-diagnostics", env=env)
    messages = [json.loads(row) for row in output.splitlines()]
    mine = [m for m in messages if m.get("package_id") == package["id"]]
    artifact, = [m for m in mine if m.get("executable") and m["target"]["name"] == "FioPlayer"]
    script, = [m for m in mine if m["reason"] == "build-script-executed"]
    built = dict(script["env"])
    if built["FIO_MAC_RUNTIME_KIND"] != "portable":
        raise SystemExit("The build did not use the portable runtime profile.")
    info = bundle.bundle_info(package["version"], dict(built, FIO_MAC_BREW=BREW))
    info.pop("LSEnvironment")
    info["LSMinimumSystemVersion"] = run("sw_vers", "-productVersion").split(".")[0] + ".0"
    return Path(artifact["executable"]), Path(script["out_dir"]), info


def load_commands(path):
    """(install id, [dependencies], [rpaths]) of a Mach-O file."""
    text = run("otool", "-l", path)
    ident, deps, rpaths = None, [], []
    for block in text.split("Load command")[1:]:
        cmd = re.search(r"^\s*cmd (\S+)", block, re.M)
        if not cmd:
            continue
        kind = cmd.group(1)
        if kind in ("LC_ID_DYLIB", "LC_LOAD_DYLIB", "LC_LOAD_WEAK_DYLIB", "LC_REEXPORT_DYLIB",
                    "LC_LOAD_UPWARD_DYLIB", "LC_LAZY_LOAD_DYLIB"):
            name = re.search(r"^\s*name (.+?) \(offset", block, re.M).group(1)
            if kind == "LC_ID_DYLIB":
                ident = name
            else:
                deps.append((name, kind == "LC_LOAD_WEAK_DYLIB"))
        elif kind == "LC_RPATH":
            rpaths.append(re.search(r"^\s*path (.+?) \(offset", block, re.M).group(1))
    return ident, deps, rpaths


def resolve(ref, owner, rpaths, weak=False):
    """The real file a load command refers to, or None for a system library
    (or a weak import that is absent on the build machine too)."""
    if ref.startswith(SYSTEM):
        return None
    if ref.startswith("@rpath/"):
        rest = ref[len("@rpath/"):]
        if rest.startswith("libswift"):
            return None  # Part of macOS since 10.14.4, found through /usr/lib/swift.
        for rp in rpaths:
            base = rp.replace("@loader_path", str(owner.parent)).replace("@executable_path", str(owner.parent))
            candidate = Path(base) / rest
            if candidate.exists():
                return candidate.resolve()
        if weak:
            return None
        raise SystemExit(f"{owner} needs {ref}, which no rpath of it resolves.")
    if ref.startswith("@loader_path/"):
        return (owner.parent / ref[len("@loader_path/"):]).resolve()
    path = Path(ref)
    if path.is_absolute() and path.exists():
        real = path.resolve()
        if str(real).startswith(BREW + "/"):
            return real
    raise SystemExit(f"{owner} loads {ref} from outside Homebrew and macOS; review it first.")


def loader_modules():
    text = LOADERS.read_text()
    return [Path(m) for m in re.findall(r'^"(/[^"]+\.(?:so|dylib))"', text, re.M)], text


def closure(roots):
    """Every Homebrew library reachable from the roots: {name: source path}."""
    files, queue, seen = {}, list(roots), set()
    while queue:
        src = queue.pop()
        if src in seen:
            continue
        seen.add(src)
        _, deps, rpaths = load_commands(src)
        for ref, weak in deps:
            real = resolve(ref, src, rpaths, weak)
            if real is None:
                continue
            if real.name in files and files[real.name] != real:
                raise SystemExit(f"Two libraries are both named {real.name}: {files[real.name]} and {real}")
            files[real.name] = real
            queue.append(real)
    return files


def rewrite(path, source, is_exe):
    """Point a staged copy's load commands at the app's Frameworks folder."""
    ident, deps, rpaths = load_commands(source)
    args = []
    if ident and not is_exe:
        args += ["-id", f"@rpath/{path.name}"]
    for ref, weak in deps:
        real = resolve(ref, source, rpaths, weak)
        if real is not None and ref != f"@rpath/{real.name}":
            args += ["-change", ref, f"@rpath/{real.name}"]
    for rp in dict.fromkeys(rpaths):
        if rp != "/usr/lib/swift":
            args += ["-delete_rpath", rp]
    args += ["-add_rpath", "@executable_path/../Frameworks" if is_exe else "@loader_path"]
    path.chmod(0o755)
    run("install_name_tool", *args, path)


def stage_resources(resources, loaders_text, modules):
    share = resources / "share"
    for theme in ("Adwaita", "hicolor"):
        shutil.copytree(Path(BREW) / "share/icons" / theme, share / "icons" / theme, symlinks=False)
    schemas = share / "glib-2.0/schemas"
    schemas.mkdir(parents=True)
    shutil.copy2(Path(BREW) / "share/glib-2.0/schemas/gschemas.compiled", schemas)
    shutil.copytree(Path(BREW) / "etc/fonts", resources / "etc/fonts", symlinks=False)
    template = loaders_text
    for module in modules:
        template = template.replace(f'"{module}"', f'"{PLACEHOLDER}/{module.resolve().name}"')
    template = re.sub(r"^#.*\n", "", template, flags=re.M)
    if BREW in template:
        raise SystemExit("The GdkPixbuf loader cache still names Homebrew.")
    cache = resources / "lib/gdk-pixbuf-2.0/loaders.cache.in"
    cache.parent.mkdir(parents=True)
    cache.write_text(template)


def formula_of(path):
    m = re.match(re.escape(BREW) + r"/Cellar/([^/]+)/([^/]+)/", str(path))
    if not m:
        raise SystemExit(f"Can't tell which Homebrew formula installed {path}")
    return m.group(1), m.group(2)


def notices(resources, sources):
    """List the bundled formulas with versions and licenses, and copy their notices."""
    names = sorted({formula_of(p)[0] for p in sources})
    data = json.loads(run("brew", "info", "--json=v2", *names))["formulae"]
    rows = []
    out = resources / "third-party"
    for f in data:
        version = f["installed"][0]["version"]
        rows.append({"formula": f["name"], "version": version, "license": f.get("license"),
                     "homepage": f.get("homepage")})
        keg = Path(BREW) / "Cellar" / f["name"] / version
        for notice in sorted(keg.glob("*")):
            if re.match(r"(?i)(licen[cs]e|copying|notice|authors|copyright)", notice.name) and notice.is_file():
                dest = out / f["name"] / notice.name
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(notice, dest)
    (resources / "THIRD_PARTY-macOS.json").write_text(json.dumps(rows, indent=2) + "\n")
    return rows


def rust_notices(resources):
    """License texts of the Rust crates and standard library in the executable."""
    path = ROOT / "tools/build-linux-release.py"
    spec = importlib.util.spec_from_file_location("linux_release", path)
    release = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(release)
    _, identity, _, library = release.rust_library_inputs()
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                              "--filter-platform", TARGET))
    text = release.notices(
        metadata, "The bundled GTK, mpv, FFmpeg and other libraries are listed in "
        "THIRD_PARTY-macOS.json, with their licenses in the third-party folder.", "LICENSE")
    (resources / "copyright").write_text(text, encoding="utf-8")
    release.stage_rust_library_notices(resources, identity, library)


def assemble(nightly, staging):
    exe_src, out_dir, info = build(nightly)
    version = info["FioBuildVersion"]
    app = staging / (info["CFBundleName"] + ".app")
    contents = app / "Contents"
    frameworks, resources = contents / "Frameworks", contents / "Resources"
    for d in (contents / "MacOS", frameworks, resources):
        d.mkdir(parents=True)
    exe = contents / "MacOS" / info["CFBundleExecutable"]
    shutil.copy2(exe_src, exe)
    mpv = (Path(BREW) / "lib/libmpv.2.dylib").resolve()
    modules, loaders_text = loader_modules()
    files = closure([exe_src, mpv, *[m.resolve() for m in modules]])
    files[mpv.name] = mpv
    for m in modules:
        files[m.resolve().name] = m.resolve()
    for name, src in files.items():
        shutil.copy2(src, frameworks / name)
    # Fio dlopens exactly Contents/Frameworks/libmpv.2.dylib.
    if mpv.name != "libmpv.2.dylib":
        raise SystemExit(f"Unexpected libmpv file name {mpv.name}")
    rewrite(exe, exe_src, True)
    for name, src in files.items():
        rewrite(frameworks / name, src, False)
    stage_resources(resources, loaders_text, modules)
    for filename in ("LICENSE", "THIRD_PARTY.md"):
        shutil.copy2(ROOT / filename, resources / filename)
    rows = notices(resources, files.values())
    rust_notices(resources)
    (resources / "runtime-receipt.json").write_text(json.dumps({
        "schema": "fio-macos-runtime-closure-v1", "version": version, "architecture": "arm64",
        "libmpv": "Contents/Frameworks/libmpv.2.dylib"}) + "\n")
    plist = contents / "Info.plist"
    plist.write_bytes(plistlib.dumps(info))
    run("plutil", "-lint", plist)
    icons = staging / "Fio.iconset"
    bundle.iconset(icons, out_dir)
    run("iconutil", "-c", "icns", "-o", resources / "Fio.icns", icons)
    for name in sorted(files):
        run("codesign", "--force", "--sign", "-", frameworks / name)
    run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--strict", "--deep", app)
    audit(app)
    return app, version, files, rows


def audit(app):
    """No load command or rpath in the app may point outside it or macOS."""
    bad = []
    for path in sorted(app.rglob("*")):
        if not path.is_file() or path.is_symlink():
            continue
        if run("file", "-b", path).find("Mach-O") < 0:
            continue
        ident, deps, rpaths = load_commands(path)
        for ref, _ in deps:
            if not (ref.startswith(SYSTEM) or ref.startswith("@rpath/")):
                bad.append(f"{path.name}: {ref}")
        for rp in rpaths:
            if rp not in ("@loader_path", "@executable_path/../Frameworks", "/usr/lib/swift"):
                bad.append(f"{path.name}: rpath {rp}")
    if bad:
        raise SystemExit("The app still loads from outside itself:\n" + "\n".join(bad))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nightly", type=int, default=0)
    parser.add_argument("--out", type=Path, default=ROOT / "artifacts/macos-standalone")
    args = parser.parse_args()
    if run("uname", "-m") != "arm64" or not Path(BREW).is_dir():
        raise SystemExit("Run this on an Apple Silicon Mac with Homebrew in /opt/homebrew.")
    args.out.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix="fio-app-", dir=args.out))
    app, version, files, rows = assemble(args.nightly, staging)
    dest = args.out / f"Fio-{version}"
    if dest.exists():
        raise SystemExit(f"{dest} exists; move the earlier build away first.")
    staging.rename(dest)
    app = dest / app.name
    manifest = {
        "version": version,
        "app": app.name,
        "formulas": rows,
        "files": {name: {"source": str(src), "formula": formula_of(src)[0],
                         "sha256": hashlib.sha256((app / "Contents/Frameworks" / name).read_bytes()).hexdigest()}
                  for name, src in sorted(files.items())},
    }
    (dest / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    size = sum(p.stat().st_size for p in app.rglob("*") if p.is_file())
    print(f"Built {app} with {len(files)} bundled libraries from {len(rows)} formulas, {size // 1048576} MiB.")


if __name__ == "__main__":
    main()

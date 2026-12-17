"""Fetch/verify and build only Fio's pinned arm64 macOS media spine.

The build stage has no fetch step and uses a new directory. It does not build
GTK or a .app, rewrite install names, sign, notarize, upload, or publish.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from urllib.parse import urlsplit

from relocation_plan import MH_DYLIB, macho, system_dep
from verify_source_profile import ffmpeg_flags, meson_flags, required_record, text_file, unique

HERE = Path(__file__).resolve().parent
PROFILE = HERE / "source-profile-arm64.json"
DEPLOYMENT = "15.0"
ORDER = ("freetype", "fribidi", "harfbuzz", "ass", "dav1d", "placebo", "ffmpeg", "mpv")
LOCAL_ONLY = "media-spine-only-not-a-distributable"
MAX_ARCHIVE = 64 << 20
ORIGINS = {"codeload.github.com", "download.videolan.org", "github.com",
           "release-assets.githubusercontent.com", "objects.githubusercontent.com", "ffmpeg.org",
           "files.pythonhosted.org"}

# Upstream's release tar carries empty git-submodule folders. Use its own
# Meson target PYTHONPATH layout but supply hash-pinned pure Python sources.
GENERATOR_SOURCES = {
    "jinja2": {
        "version": "3.1.6", "vendor_dir": "jinja",
        "archive": "jinja2-3.1.6.tar.gz",
        "url": "https://files.pythonhosted.org/packages/source/j/jinja2/jinja2-3.1.6.tar.gz",
        "sha256": "0137fb05990d35f1275a587e9aee6d56da821fc83491a0fb838183be43f66d6d",
    },
    "markupsafe": {
        "version": "3.0.4", "vendor_dir": "markupsafe",
        "archive": "markupsafe-3.0.4.tar.gz",
        "url": "https://files.pythonhosted.org/packages/source/m/markupsafe/markupsafe-3.0.4.tar.gz",
        "sha256": "2e9ad7dd851bf45fab9f75cbff4cb493fee9979e8d8c7c9c3ee119022518edd6",
    },
}
SHADER_INPUTS = ("src/shaders.c", "src/renderer.c", "src/shaders/colorspace.c")
EXTRA_OPTIONS = {
    "freetype": {"png": "disabled", "zlib": "system"},
    "fribidi": {"docs": "false", "bin": "false", "tests": "false"},
    "harfbuzz": {"glib": "disabled", "gobject": "disabled", "cairo": "disabled",
                 "docs": "disabled", "utilities": "disabled", "png": "disabled"},
    "mpv": {"tests": "false", "fuzzers": "false", "manpage-build": "disabled"},
}


def need(ok, why):
    if not ok:
        raise ValueError(why)


def safe_dir(path, fresh=False):
    p = Path(path)
    need(p.is_absolute() and "\n" not in str(p) and "\r" not in str(p),
         "Use an absolute isolated path")
    need(not p.is_symlink(), f"Refusing symlink directory: {p.name}")
    a = p.resolve()
    need(a != Path("/") and not any(a.is_relative_to(base) for base in
         map(Path, ("/opt/homebrew", "/usr/local", "/System", "/Library", "/Applications", "/usr", "/bin"))),
         "Keep work out of the native system and installed Homebrew prefixes")
    if fresh:
        need(a.parent.is_dir(), "Create the parent work folder before running")
        a.mkdir(mode=0o700)
    return a


def profile():
    obj = json.loads(PROFILE.read_text(encoding="utf-8"), object_pairs_hook=unique)
    need(obj.get("schema") == "fio-macos-arm64-source-candidates-v1"
         and obj.get("architecture") == "arm64" and obj.get("os_target") == DEPLOYMENT,
         "Wrong runtime source-profile target")
    selected = {}
    for unit in obj["components"]:
        name = required_record(unit)
        if name in ORDER:
            need(name not in selected and unit["role"] == "core-source", f"Duplicate/non-core source: {name}")
            selected[name] = unit
    need(set(selected) == set(ORDER) and len({r["archive"] for r in selected.values()}) == len(ORDER),
         "Missing source or duplicate archive name")
    return obj, selected


def url_ok(url, origins=ORIGINS):
    parts = urlsplit(url)
    need(parts.scheme == "https" and parts.hostname in origins and not parts.username
         and not parts.password and parts.port in (None, 443), "Refusing unreviewed source origin")


class OfficialRedirects(urllib.request.HTTPRedirectHandler):
    def __init__(self, origins=ORIGINS):
        super().__init__()
        self.origins = origins

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        url_ok(newurl, self.origins)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def hashed(cache, row):
    p = Path(cache) / row["archive"]
    need(not p.is_symlink() and p.is_file() and 0 < p.stat().st_size <= MAX_ARCHIVE,
         f"Missing/invalid source: {row['archive']}")
    with p.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    need(digest == row["sha256"], f"Source SHA-256 differs: {row['archive']}")
    return p


def fetch(cache, entries, *, order=ORDER, origins=ORIGINS):
    cache.mkdir(mode=0o700, exist_ok=True)
    client = urllib.request.build_opener(OfficialRedirects(origins))
    for name in (*order, *(key for key in entries if key not in order)):
        row = entries[name]
        p = cache / row["archive"]
        if not p.exists():
            url_ok(row["url"], origins)
            request = urllib.request.Request(row["url"], headers={"User-Agent": "Fio-source-verifier"})
            with client.open(request, timeout=45) as source, tempfile.NamedTemporaryFile(dir=cache) as tmp:
                url_ok(source.geturl(), origins)
                digest = hashlib.sha256()
                size = 0
                while data := source.read(1 << 20):
                    size += len(data)
                    need(size <= MAX_ARCHIVE, "Source archive exceeded maximum size")
                    digest.update(data)
                    tmp.write(data)
                tmp.flush()
                need(size and digest.hexdigest() == row["sha256"], f"Upstream digest differs: {p.name}")
                # Create the final name only after verifying all bytes; do not replace an existing file.
                os.link(tmp.name, p)
        hashed(cache, row)
        print(f"Verified source {name} {row['version']} {row['sha256']}", flush=True)


def inspected_archive(t):
    members = t.getmembers()
    need(0 < len(members) < 100000 and sum(m.size for m in members) <= 512 << 20,
         "Source archive exceeded extraction bounds")
    root_names, normalized = set(), set()
    for m in members:
        p = PurePosixPath(m.name)
        need(not p.is_absolute() and p.parts and ".." not in p.parts and not set(m.name) & {"\0", "\r", "\n", "\\"},
             "Unexpected source path")
        need(m.isdir() or m.isfile() or m.issym() or m.islnk(), "Unexpected file type in source archive")
        root_names.add(p.parts[0])
        norm = p.as_posix().casefold()
        need(norm not in normalized, f"Case alias in source archive: {m.name}")
        normalized.add(norm)
    need(len(root_names) == 1, "Unexpected source archive roots")
    return root_names.pop(), members


def generator_package(cache, name, row):
    with tarfile.open(hashed(cache, row)) as archive:
        root, members = inspected_archive(archive)
        need(root == f"{name}-{row['version']}", f"Unexpected {name} source archive root")
        prefix = PurePosixPath(root, "src", name)
        module = {}
        for member in members:
            source = PurePosixPath(member.name)
            if not source.is_relative_to(prefix) or source.suffix != ".py":
                continue
            file = source.relative_to(prefix)
            need(member.isfile() and member.size <= (1 << 20), f"Unexpected {name} Python source")
            need(all(re.fullmatch(r"[A-Za-z0-9_.-]+", part) for part in file.parts),
                 f"Unexpected {name} Python source path")
            module[file] = archive.extractfile(member).read()
        required = {PurePosixPath("__init__.py")}
        if name == "markupsafe":
            required.add(PurePosixPath("_native.py"))
        notice = text_file(archive, f"{root}/LICENSE.txt")
        need(required <= module.keys() and 0 < len(module) <= 100 and notice.strip(),
             f"Incomplete {name} generator source or license")
        return module


def stage_generators(cache, tree):
    for name, row in GENERATOR_SOURCES.items():
        directory = tree / "3rdparty" / row["vendor_dir"]
        need(directory.is_dir() and not directory.is_symlink() and not any(directory.iterdir()),
             f"Expected unpopulated libplacebo vendor directory for {name}")
        files = generator_package(cache, name, row)
        dest = directory / "src" / name
        dest.mkdir(mode=0o700, parents=True)
        for rel, data in files.items():
            path = dest.joinpath(*rel.parts)
            path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            with path.open("xb") as f:
                f.write(data)


def check_generators(cache, placebo, work):
    with tarfile.open(hashed(cache, placebo)) as source:
        root, members = inspected_archive(source)
        source.extractall(work, members=members, filter="data")
    tree = work / root
    stage_generators(cache, tree)
    env = {
        "PATH": "/usr/bin:/bin", "LANG": "C", "HOME": str(work),
        "PYTHONPATH": os.pathsep.join(str(tree / "3rdparty" / r["vendor_dir"] / "src")
                                     for r in GENERATOR_SOURCES.values()),
    }
    output = work / "generated"
    output.mkdir(mode=0o700)
    generated = {}
    for rel in SHADER_INPUTS:
        dest = output / rel
        dest.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        command = [sys.executable, "-B", "-S", "tools/glsl_preproc/main.py", "--strip", rel, str(dest)]
        subprocess.run(command, cwd=tree, env=env, check=True)
        # Upstream --strip can legitimately preserve files with no generated
        # preprocess macros. Exit status and a C output are the regression gate.
        need(dest.stat().st_size > 1000 and b"libplacebo" in dest.read_bytes()[:512],
             f"Generator produced no meaningful source for {rel}")
        generated[rel] = digest_file(dest)
    return generated


def inspect_sources(cache, meta, entries):
    report = {}
    for name, row in GENERATOR_SOURCES.items():
        generator_package(cache, name, row)
    for name in ORDER:
        row = entries[name]
        with tarfile.open(hashed(cache, row)) as archive:
            root, members = inspected_archive(archive)
            files = {m.name for m in members if m.isfile()}
            need(all(f"{root}/{notice}" in files for notice in row["notice_candidates"]),
                 f"Missing expected upstream notices: {name}")
            opts = dict(row["meson_options"], **EXTRA_OPTIONS.get(name, {}))
            if name == "ffmpeg":
                ffmpeg_flags(text_file(archive, f"{root}/configure"), meta["ffmpeg_configure"])
            else:
                configs = files & {f"{root}/meson_options.txt", f"{root}/meson.options"}
                need(len(configs) == 1, f"Missing pinned Meson option file: {name}")
                meson_flags(text_file(archive, configs.pop()), opts)
            report[name] = {"root": root, "options": opts}
    return report


def query(*args, env=None):
    return subprocess.check_output(args, text=True, env=env).strip()


def tool(name, system=False):
    executable = f"/usr/bin/{name}" if system else shutil.which(name)
    need(executable and Path(executable).is_file(), f"Missing required native tool: {name}")
    return str(Path(executable).resolve())


def native_guard(xcode_build):
    need(platform.system() == "Darwin" and platform.machine() == "arm64",
         "Native build requires an Apple Silicon macOS host, not a cross-check")
    v = platform.mac_ver()[0]
    need(v and int(v.split(".")[0]) >= 15, "Build on the supported macOS floor or newer")
    need(re.fullmatch(r"[A-Z0-9]+", xcode_build), "Pin the expected Xcode build number")
    specs = query(tool("xcodebuild", True), "-version")
    need(f"Build version {xcode_build}" in specs.splitlines(), "Active Xcode does not match its pin")
    return {"os": v, "xcode": specs, "sdk": query(tool("xcrun", True), "--sdk", "macosx", "--show-sdk-version")}


def digest_file(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def dylib_names(prefix):
    directory = prefix / "lib"
    libs = {}
    for lib in sorted(directory.glob("*.dylib")):
        if lib.is_symlink():
            need(lib.resolve().parent == directory and lib.resolve().is_file(),
                 f"Unexpected native library alias {lib.name}")
        else:
            need(lib.is_file(), f"Unexpected native library object {lib.name}")
            libs[lib.name] = digest_file(lib)
    return libs


def describe_libs(prefix, owners, stable):
    directory = prefix / "lib"
    rows = []
    for name, sha in stable.items():
        path = directory / name
        image = macho(path)
        need(image and image["filetype"] == MH_DYLIB, f"Not a staged arm64 dylib: {name}")
        need(image["minimum"] <= (15,0,0), f"{name} raises the announced deployment floor")
        resolved = []
        for reference in image["deps"]:
            if system_dep(reference):
                resolved.append({"system":reference})
                continue
            if reference.startswith(("@rpath/","@loader_path/")):
                tail = reference.split("/",1)[1]
                need("/" not in tail and tail not in {".",".."}, f"Unexpected native loader path in {name}")
                target = directory / tail
            else:
                target = Path(reference)
            need(target.is_absolute() and target.resolve().parent == directory
                 and target.resolve().name in stable,
                 f"Foreign dependency from {name}: {reference}")
            resolved.append({"local":target.resolve().name,"source":owners[target.resolve().name]})
        for anchor in image["rpaths"]:
            need(anchor == str(directory) or anchor.startswith(("@rpath/","@loader_path/","@executable_path/")),
                 f"Foreign search path in {name}")
        rows.append({"file":name,"sha256":sha,"source":owners[name],
                     "minimum_macos":".".join(map(str,image["minimum"])),"imports":resolved})
    return rows


def native_files(work, prefix, sdk, programs, *, local_search=False):
    flags = ["-arch", "arm64", "-mmacosx-version-min=" + DEPLOYMENT, "-isysroot", sdk]
    link_flags = flags + ["-Wl,-headerpad_max_install_names"]
    if local_search:
        flags = [*flags, "-I" + str(prefix / "include")]
        link_flags += ["-L" + str(prefix / "lib")]
    def quote(s):
        return "'" + str(s).replace("\\", "\\\\").replace("'", "\\'") + "'"
    def arr(a):
        return "[" + ", ".join(quote(z) for z in a) + "]"
    native = work / "arm64-native.ini"
    native.write_text("[binaries]\n"
        f"c = {quote(programs['clang'])}\ncpp = {quote(programs['clang++'])}\n"
        f"objc = {quote(programs['clang'])}\nobjcpp = {quote(programs['clang++'])}\n"
        f"pkg-config = {quote(programs['pkgconf'])}\n"
        "[built-in options]\n"
        f"c_args = {arr(flags)}\ncpp_args = {arr(flags)}\n"
        f"objc_args = {arr(flags)}\nobjcpp_args = {arr(flags)}\n"
        f"c_link_args = {arr(link_flags)}\ncpp_link_args = {arr(link_flags)}\n"
        f"objc_link_args = {arr(link_flags)}\nobjcpp_link_args = {arr(link_flags)}\n",
        encoding="utf-8")
    return native, flags, link_flags


def compile_all(meta, entries, checked, cache, work, jobs, xcode_build, through):
    host = native_guard(xcode_build)
    sdk = query(tool("xcrun", True), "--sdk", "macosx", "--show-sdk-path")
    need(Path(sdk).is_absolute() and Path(sdk).is_dir(), "Invalid native macOS SDK path")
    programs = {name: tool(name) for name in ("meson", "ninja", "pkgconf", "python3")}
    for name in ("clang", "clang++"):
        programs[name] = query(tool("xcrun", True), "--find", name)
    versions = {name: query(path, "--version").splitlines()[0] for name, path in programs.items()}
    prefix, trees, builds, home, temp = [work / k for k in ("prefix", "source", "build", "home", "tmp")]
    for folder in (prefix, trees, builds, home, temp):
        folder.mkdir(mode=0o700)
    native, flags, links = native_files(work, prefix, sdk, programs)
    path = ":".join(dict.fromkeys([str(Path(q).parent) for q in programs.values()]
                                  + ["/usr/bin","/bin","/usr/sbin","/sbin"]))
    env = {"PATH":path, "LANG":"C", "LC_ALL":"C", "HOME":str(home), "TMPDIR":str(temp),
           "SDKROOT":sdk, "MACOSX_DEPLOYMENT_TARGET":DEPLOYMENT, "SOURCE_DATE_EPOCH":"0",
           "PYTHONNOUSERSITE":"1", "PYTHONDONTWRITEBYTECODE":"1",
           "CC":programs["clang"],"CXX":programs["clang++"],"PKG_CONFIG":programs["pkgconf"],
           "PKG_CONFIG_PATH":"", "PKG_CONFIG_LIBDIR":f"{prefix}/lib/pkgconfig:{prefix}/share/pkgconfig"}
    done, effective, owners = [], {}, {}
    prior = {}
    for name in ORDER[:ORDER.index(through)+1]:
        row = entries[name]
        print(f"==> Fio macOS media source build {len(done)+1}/{ORDER.index(through)+1}: {name}", flush=True)
        with tarfile.open(hashed(cache, row)) as tar:
            root, members = inspected_archive(tar)
            # Keep each freshly verified source isolated; data filter forbids escaping links.
            tree_parent = trees / name
            tree_parent.mkdir(mode=0o700)
            tar.extractall(tree_parent, members=members, filter="data")
        tree = tree_parent / root
        if name == "placebo":
            stage_generators(cache, tree)
        output = builds / name
        if name == "ffmpeg":
            output.mkdir(mode=0o700)
            args = [str(tree / "configure"), "--prefix=" + str(prefix), "--cc=" + programs["clang"],
                    "--cxx=" + programs["clang++"], "--pkg-config=" + programs["pkgconf"],
                    "--extra-cflags=" + shlex.join(flags), "--extra-ldflags=" + shlex.join(links)]
            args += meta["ffmpeg_configure"]
            subprocess.run(args, cwd=output, env=env, check=True)
            header = (output / "config.h").read_text(encoding="utf-8")
            lines = set(header.splitlines())
            for feat in ("SECURETRANSPORT","LIBDAV1D","GPL","VERSION3"):
                need(f"#define CONFIG_{feat} 1" in lines, f"FFmpeg did not build requested {feat}")
            for feat in ("NONFREE","LIBZVBI","OPENSSL"):
                need(f"#define CONFIG_{feat} 1" not in lines, f"FFmpeg enabled unexpected {feat}")
            subprocess.run([tool("make",True),"-j",str(jobs)],cwd=output,env=env,check=True)
            subprocess.run([tool("make",True),"install"],cwd=output,env=env,check=True)
            effective[name] = {"configure": meta["ffmpeg_configure"], "required": ["SECURETRANSPORT","LIBDAV1D","GPL","VERSION3"]}
        else:
            opts = ["-D" + k + "=" + v for k,v in sorted(checked[name]["options"].items())]
            subprocess.run([programs["meson"],"setup",str(output),str(tree),
                            "--native-file",str(native),"--prefix",str(prefix),"--libdir","lib",
                            "--buildtype=release","--default-library=shared","--auto-features=disabled",
                            "--wrap-mode=nodownload",*opts],env=env,check=True)
            subprocess.run([programs["ninja"],"-C",str(output),"-j",str(jobs)],env=env,check=True)
            subprocess.run([programs["ninja"],"-C",str(output),"install"],env=env,check=True)
            configuration = json.loads((output/"meson-info/intro-buildoptions.json").read_text(encoding="utf-8"))
            names = {entry["name"]:entry["value"] for entry in configuration}
            for k,v in checked[name]["options"].items():
                actual = names[k]
                normalized = (str(actual).lower() if type(actual) is bool else
                              ",".join(actual) if isinstance(actual, list) else actual)
                need(normalized == v, f"Unexpected effective {name} option {k}")
            effective[name] = {"meson": checked[name]["options"], "inspect":"meson-info/intro-buildoptions.json"}
        now = dylib_names(prefix)
        need(all(now.get(k) == v for k,v in prior.items()), f"{name} replaced an earlier component's library")
        additions = set(now) - set(prior)
        need(bool(additions), f"{name} installed no new shared Apple Silicon library")
        owners.update({new:name for new in additions})
        prior = now
        done.append(name)

    native_libs = describe_libs(prefix, owners, prior)
    if through=="mpv":
        need((prefix/"lib/libmpv.2.dylib").is_file(), "No libmpv ABI-2 dylib in native prefix")
        need(any(x["file"].startswith("libavcodec.") for x in native_libs), "No locally built FFmpeg dylib")
    report = {"status":LOCAL_ONLY,"through":through,"build_order":done,"minimum_macos":DEPLOYMENT,
              "host":host,"tools":versions,"sources":{n:entries[n]["sha256"] for n in done},
              "effective_options":effective,"native_shape":native_libs,
              "shader_generator_sources":{n:r["sha256"] for n,r in GENERATOR_SOURCES.items()}
                 if "placebo" in done else {},
              "gtk_bundle_clean_mac_signing_not_tested":True}
    (work/"media-spine-receipt.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print(f"{LOCAL_ONLY}: {len(done)} source builds, {len(native_libs)} native dylibs")


def main():
    p=argparse.ArgumentParser(description=__doc__)
    mode=p.add_subparsers(dest="mode",required=True)
    mode.add_parser("plan")
    for n in ("fetch","verify","check-generators","build"):
        cmd=mode.add_parser(n)
        cmd.add_argument("--archives",type=Path,required=True)
        if n in ("check-generators","build"):
            cmd.add_argument("--work",type=Path,required=True)
        if n=="build":
            cmd.add_argument("--xcode-build",required=True)
            cmd.add_argument("--jobs",type=int,default=min(8,os.cpu_count() or 2))
            cmd.add_argument("--through",choices=ORDER,default="mpv")
    args=p.parse_args()
    try:
        meta,entries=profile()
        if args.mode=="plan":
            print(json.dumps({"status":"planning-only","order":ORDER,"minimum_macos":DEPLOYMENT,
                              "builds_app":False,"sources":[entries[n] for n in ORDER],
                              "shader_generator_sources":GENERATOR_SOURCES,
                              "ffmpeg_configure":meta["ffmpeg_configure"],
                              "meson_options":{n:dict(entries[n]["meson_options"],**EXTRA_OPTIONS.get(n,{}))
                                               for n in ORDER if n!="ffmpeg"}},indent=2))
            return
        cache=safe_dir(args.archives)
        if args.mode=="fetch":
            fetch(cache,{**entries,**GENERATOR_SOURCES})
        elif args.mode=="verify":
            parsed=inspect_sources(cache,meta,entries)
            print(json.dumps({"status":"offline-source-preflight-only","order":list(parsed),
                              "source_verified":len(parsed),
                              "shader_generator_sources_verified":list(GENERATOR_SOURCES)}))
        elif args.mode=="check-generators":
            generated=check_generators(cache,entries["placebo"],safe_dir(args.work,fresh=True))
            print(json.dumps({"status":"offline-shader-generators-only","generated":generated}))
        else:
            need(1<=args.jobs<=32,"Use 1 to 32 compile jobs")
            native_guard(args.xcode_build)
            parsed=inspect_sources(cache,meta,entries)
            w=safe_dir(args.work,fresh=True)
            compile_all(meta,entries,parsed,cache,w,args.jobs,args.xcode_build,args.through)
    except (OSError,ValueError,KeyError,TypeError,tarfile.TarError,subprocess.CalledProcessError) as exc:
        p.exit(1,f"Fio media spine blocked: {exc}\n")


if __name__=="__main__":
    main()

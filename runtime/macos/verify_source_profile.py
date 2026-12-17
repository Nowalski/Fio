"""Verify locked upstream source bytes and candidate flags without compiling.

Run against an already fetched source folder. Does not download, extract or
execute sources. A pass is not native link, license or distribution evidence.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import tarfile
from urllib.parse import urlsplit

PIN = re.compile(r"[0-9a-f]{64}", re.ASCII)
BASENAME = re.compile(r"[A-Za-z0-9_.+-]+\.tar\.(?:xz|gz|bz2)", re.ASCII)
OPTION = re.compile(r"(?m)^\s*option\(\s*'([a-zA-Z0-9_-]+)'")
VALID_STATE = "planning-only-no-native-build"


def need(ok, msg):
    if not ok:
        raise ValueError(msg)


def unique(pairs):
    out = {}
    for key, value in pairs:
        need(key not in out, f"Duplicate profile key {key}")
        out[key] = value
    return out


def text_file(tar, filename, cap=1 << 20):
    member = tar.getmember(filename)
    need(member.isfile() and member.size <= cap, f"Invalid source member {filename}")
    stream = tar.extractfile(member)
    return stream.read().decode("utf-8")


def meson_flags(text, flags):
    matches = list(OPTION.finditer(text))
    specs = {}
    for i, m in enumerate(matches):
        option = m.group(1)
        section = text[m.end():matches[i+1].start() if i+1 < len(matches) else len(text)]
        kind = re.search(r"\btype\s*:\s*'([a-z]+)'", section)
        need(option not in specs and kind is not None, f"Ambiguous Meson option: {option}")
        choices = re.search(r"\bchoices\s*:\s*\[(.*?)\]", section, re.S)
        allowed = {"boolean": {"true","false"}, "feature": {"auto","enabled","disabled"}}.get(kind.group(1))
        if choices and kind.group(1) in {"array", "combo"}:
            allowed = set(re.findall(r"'([^']+)'", choices.group(1)))
        specs[option] = (kind.group(1), allowed)
    for name, value in flags.items():
        need(name in specs, f"Unknown Meson option {name}")
        kind, allowed = specs[name]
        need(isinstance(value, str) and value.isprintable() and value,
             f"Invalid {name} option value")
        values = set(value.split(",")) if kind == "array" else {value}
        if allowed is not None:
            need(values <= allowed, f"Unexpected Meson {name}={value}; expected {sorted(allowed)}")
        else:
            need(kind in {"array","string"}, f"Unhandled Meson {name} type {kind}")
    return len(flags)


def ffmpeg_flags(configure, flags):
    seen = set()
    for flag in flags:
        need(isinstance(flag, str) and flag.startswith("--") and flag.isprintable(),
             "Unexpected FFmpeg option")
        name = flag.partition("=")[0]
        need(name not in seen, f"Repeated FFmpeg flag {name}")
        seen.add(name)
        if name not in configure:
            feature = re.fullmatch(r"--(?:enable|disable)-([a-z0-9_-]+)", name)
            need(feature and re.search(r"(?<![A-Za-z0-9_])" + re.escape(feature.group(1))
                                       + r"(?![A-Za-z0-9_])", configure),
                 f"Unknown FFmpeg switch {name}")
    need({"--disable-autodetect","--disable-nonfree","--enable-securetransport"} <= seen,
         "FFmpeg must use the stated platform TLS and dependency policy")
    return len(seen)


def required_record(row):
    keys = {"name","version","role","archive","url","sha256","digest_reference","notice_candidates","meson_options"}
    need(isinstance(row, dict) and set(row) == keys, "Unrecognized source component record")
    name=row["name"]
    need(isinstance(name,str) and re.fullmatch(r"[a-z0-9][a-z0-9+_-]*",name), "Invalid component name")
    need(isinstance(row["archive"],str) and BASENAME.fullmatch(row["archive"]), f"{name}: invalid archive basename")
    need(isinstance(row["sha256"], str) and PIN.fullmatch(row["sha256"]), f"{name}: invalid checksum")
    origin=urlsplit(row["url"])
    need(origin.scheme=="https" and origin.hostname and origin.username is None and origin.password is None,
         f"{name}: invalid or credentialed source origin")
    need(row["role"] in {"core-source","profile-choice","fallback-source"}, f"{name}: invalid source role")
    need(isinstance(row["meson_options"],dict) and isinstance(row["notice_candidates"],list) and
         row["notice_candidates"], f"{name}: no review material")
    return name


def verify(profile, source_dir):
    need(profile.get("schema") == "fio-macos-arm64-source-candidates-v1" and
         profile.get("state") == VALID_STATE and profile.get("architecture")=="arm64"
         and profile.get("os_target")=="15.0", "Not the candidate source-only arm64 profile")
    need(source_dir.is_dir() and not source_dir.is_symlink(), "Use the explicit archive directory")
    result = []
    sources=profile["components"]
    names, filenames = set(), set()
    need(0<len(sources)<=64, "Unexpected candidate inventory size")
    for unit in sources:
        name=required_record(unit)
        file=unit["archive"]
        need(name not in names and file not in filenames, f"Duplicate source {name}")
        names.add(name)
        filenames.add(file)
        source = source_dir / file
        need(not source.is_symlink(), f"Source symlink blocked: {file}")
        if unit["role"]=="fallback-source" and not source.exists():
            result.append({"name":name,"status":"optional-fallback-not-present"})
            continue
        need(source.is_file() and 0<source.stat().st_size<128<<20, f"Source missing or too large: {file}")
        with source.open("rb") as f:
            h=hashlib.file_digest(f,"sha256").hexdigest()
        need(h==unit["sha256"], f"Wrong source bytes: {file}")
        with tarfile.open(source) as tar:
            members = tar.getmembers()
            need(0 < len(members) < 100000, f"Invalid archive population: {file}")
            roots = {m.name.split("/",1)[0] for m in members
                     if not PurePosixPath(m.name).is_absolute() and ".." not in PurePosixPath(m.name).parts}
            need(len(roots)==1, f"Archive does not have one canonical source root: {file}")
            root, = roots
            files = {m.name for m in members if m.isfile()}
            notices = []
            for item in unit["notice_candidates"]:
                need(isinstance(item,str) and not PurePosixPath(item).is_absolute()
                     and ".." not in PurePosixPath(item).parts, f"Unsafe notice path: {name}")
                notice = f"{root}/{item}"
                need(notice in files, f"{name}: review actual upstream notice path {item}")
                notices.append(item)
            checked=0
            flags=unit["meson_options"]
            if flags:
                names_in_tar=files & {f"{root}/meson.options",f"{root}/meson_options.txt"}
                need(len(names_in_tar)==1, f"No exact upstream Meson option file: {name}")
                opt,=names_in_tar
                checked+=meson_flags(text_file(tar,opt),flags)
            if name=="ffmpeg":
                checked+=ffmpeg_flags(text_file(tar,f"{root}/configure"),profile["ffmpeg_configure"])
            result.append({"name":name,"sha256":h,"flags_recognized":checked,"notices_present":notices,
                           "status":"source-bytes-verified"})
    need({"mpv","ffmpeg","placebo","ass","gtk+3","glib"} <= names, "Missing top-level native input")
    return {"status":"candidate-inputs-only-not-built",
            "files_verified":sum(x["status"]=="source-bytes-verified" for x in result),
            "flags_recognized":sum(x.get("flags_recognized",0) for x in result),
            "components":result}


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("profile",type=Path)
    p.add_argument("source_dir",type=Path)
    args=p.parse_args()
    try:
        need(args.profile.stat().st_size<=1<<20,"Profile too large")
        data=json.loads(args.profile.read_text(encoding="utf-8"),object_pairs_hook=unique)
        print(json.dumps(verify(data,args.source_dir),indent=2))
    except (OSError,ValueError,KeyError,TypeError,tarfile.TarError) as exc:
        p.exit(1,f"Source review blocked: {exc}\n")


if __name__=="__main__":
    main()

"""Offline static gate for an explicitly staged Fio macOS distribution.

This tool does not edit, execute, sign or publish the app. It checks a limited,
intentional layout, not every macOS feature and not license compliance itself.
"""
from __future__ import annotations

import argparse
import hashlib
import os
import json
from pathlib import Path
import plistlib
import posixpath
import re
import stat
import struct

MAGIC64 = b"\xcf\xfa\xed\xfe"
OTHER_MACHO = {b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe", b"\xfe\xed\xfa\xce",
               b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca", b"\xca\xfe\xba\xbf", b"\xbf\xba\xfe\xca"}
ARCH = {"arm64": 0x0100000C, "x86_64": 0x01000007}
MH_EXECUTE, MH_DYLIB, MH_BUNDLE = 2, 6, 8
LOAD_DYLIB = {0xC, 0x80000018, 0x8000001F, 0x20, 0x80000023}
LOCAL_MARKERS = (b"/opt/homebrew", b"/usr/local/opt/", b"/usr/local/Cellar/", b"@@HOMEBREW_")
PLIST = "Contents/Info.plist"
RECEIPT = "Contents/Resources/runtime-receipt.json"
MPV = "Contents/Frameworks/libmpv.2.dylib"
FRAMEWORKS = "Contents/Frameworks/"
MACOS = "Contents/MacOS/"
RESOURCE_ROOT = "Contents/Resources/"
ASM = struct.Struct("<8I")
SUPPORTED_LOAD = 32 << 20
BASIC_PATH = re.compile(r"[A-Za-z0-9_.+ -]+", re.ASCII)
SHA256 = re.compile(r"[a-f0-9]{64}", re.ASCII)
SEMVER = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", re.ASCII)
OSVER = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:\.(0|[1-9][0-9]*))?", re.ASCII)


def need(ok, message):
    if not ok:
        raise ValueError(message)


def fields(value, expected, title):
    need(isinstance(value, dict) and set(value) == set(expected.split()), f"Unexpected {title} fields")
    return value


def unique(pairs):
    obj = {}
    for key, value in pairs:
        need(key not in obj, f"Duplicate manifest key: {key}")
        obj[key] = value
    return obj


def keypath(name):
    need(isinstance(name, str) and 0 < len(name) <= 512, "Invalid inventory path")
    need(all(BASIC_PATH.fullmatch(p) and p not in {".", ".."} and not p.endswith((" ", "."))
             for p in name.split("/")), f"Noncanonical inventory path: {name!r}")
    return name


def version(s, pattern):
    m = pattern.fullmatch(s) if isinstance(s, str) else None
    need(m is not None, f"Invalid version: {s!r}")
    return tuple(int(part or 0) for part in m.groups())


def unpack_os(word):
    return word >> 16, (word >> 8) & 255, word & 255


def verify_hash(p, wanted):
    need(isinstance(wanted, str) and SHA256.fullmatch(wanted), f"Bad SHA-256: {p.name}")
    with p.open("rb") as f:
        got = hashlib.file_digest(f, "sha256").hexdigest()
    need(got == wanted, f"SHA-256 mismatch: {p}")
    return got


def safe_blob(root, name):
    p = root
    for part in keypath(name).split("/"):
        p = p / part
        need(not p.is_symlink(), f"Symlink not allowed: {name}")
    need(p.is_file(), f"Missing regular file: {name}")
    return p


def has_local_prefix(p):
    # Detect non-portable build-path hints without reading large dylibs whole.
    overlap = max(map(len, LOCAL_MARKERS)) - 1
    previous = b""
    with p.open("rb") as stream:
        while data := stream.read(1 << 20):
            chunk = previous + data
            if any(marker in chunk for marker in LOCAL_MARKERS):
                return True
            previous = chunk[-overlap:]
    return False


def check_source_item(root, item):
    fields(item, "path sha256", "source item")
    p = safe_blob(root, item["path"])
    need(p.stat().st_size > 0, f"Empty source material: {item['path']}")
    verify_hash(p, item["sha256"])


def verify_sources(root, sources):
    declared = set()
    need(isinstance(sources, dict) and 0 < len(sources) <= 1000, "No source lock")
    for name, item in sources.items():
        need("/" not in keypath(name), "Invalid source component name")
        fields(item, "version license upstream archives recipe patches notices", f"{name} source")
        for field in ("version", "license", "upstream"):
            value = item[field]
            need(isinstance(value, str) and len(value) <= 512 and value.isprintable() and value.strip(),
                 f"Missing {name} source {field}")
        need(item["upstream"].startswith("https://"), f"Non-HTTPS {name} provenance reference")
        for key in ("archives", "patches", "notices"):
            need(isinstance(item[key], list) and len(item[key]) <= 128, f"Invalid {name} {key}")
            if key != "patches":
                need(bool(item[key]), f"Missing {name} {key}")
            for entry in item[key]:
                check_source_item(root, entry)
                declared.add(entry["path"])
        check_source_item(root, item["recipe"])
        declared.add(item["recipe"]["path"])
    need(set(inventory(root, bundle=False)) == declared, "Source payload inventory differs from the lock")


def source_closure(sources, owners, edges):
    need(isinstance(edges, dict) and set(edges) <= set(sources), "Unknown build input owner")
    for owner, inputs in edges.items():
        need(isinstance(inputs, list) and all(isinstance(n, str) and n in sources and n != owner for n in inputs)
             and len(set(inputs)) == len(inputs), "Invalid build input references")
    seen, todo = set(), list(owners)
    while todo:
        name = todo.pop()
        if name not in seen:
            seen.add(name)
            todo.extend(edges.get(name, ()))
    need(seen == set(sources), "Unused sources must not disguise a missing provenance record")
    return seen - owners


def check_runtime_config(name, path, physical):
    if not name.endswith((".cache", ".conf", "/settings.ini")):
        return
    need(not has_local_prefix(path), "An app-local runtime cache/config references Homebrew")
    if name.endswith(("/loaders.cache", "/immodules.cache", "/giomodule.cache", "/settings.ini")):
        need(path.stat().st_size <= (4 << 20), "Runtime loader configuration too large")
        config = path.read_text(encoding="utf-8")
        for line in config.splitlines():
            line = line.strip()
            if not line or line.startswith(("#", ";")):
                continue
            if name.endswith("/settings.ini"):
                key, _, value = line.partition("=")
                if key.strip().lower() == "gtk-modules":
                    need(all(re.fullmatch(r"[A-Za-z0-9_.+-]+", n) for n in value.strip().split(":") if n),
                         "GTK settings.ini contains a module path")
            else:
                # Loader records name a module on a single quoted line; metadata
                # records contain additional fields. Also reject absolute paths
                # in any non-comment record, including an unpacked CI prefix.
                need(not re.search(r'(?:^|[=:"\s])(?:/|[A-Za-z]:[/\\])', line),
                     "Runtime loader cache contains an absolute path")
                obj = re.fullmatch(r'"([^"]+\.(?:so|dylib))"', line)
                if obj:
                    rel = keypath(obj.group(1))
                    need((FRAMEWORKS + rel.removeprefix("Frameworks/")) in physical,
                         "Runtime loader cache names a missing packaged module")



def command_name(cmd, at):
    need(len(cmd) >= at + 2, "Truncated Mach-O string command")
    start, = struct.unpack_from("<I", cmd, 8)
    need(at <= start < len(cmd), "Bad Mach-O string offset")
    name, sep, rest = cmd[start:].partition(b"\0")
    need(name and sep and not any(rest) and all(32 <= c < 127 for c in name),
         "Missing or noncanonical Mach-O install name")
    return name.decode("ascii")


def binary(p, arch):
    with p.open("rb") as f:
        header = f.read(ASM.size)
        if header[:4] != MAGIC64:
            need(header[:4] not in OTHER_MACHO, f"Not a thin native 64-bit target: {p.name}")
            return None
        need(len(header) == ASM.size, "Truncated Mach-O header")
        _, cputype, cpusubtype, role, ncmds, size, _, _ = ASM.unpack(header)
        need(cputype == ARCH[arch], f"Wrong Mach-O architecture: {p.name}")
        need((cpusubtype & 0xffffff) == (0 if arch == "arm64" else 3),
             f"Architecture subtype exceeds the advertised baseline: {p.name}")
        need(role in {MH_EXECUTE, MH_DYLIB, MH_BUNDLE}, f"Unexpected Mach-O file type: {p.name}")
        need(ncmds <= 8192 and ncmds * 8 <= size <= SUPPORTED_LOAD, "Invalid Mach-O command table")
        commands = f.read(size)
        need(len(commands) == size, "Truncated Mach-O command table")
    deps, minimums, ids = [], [], []
    linkers = []
    at = 0
    for _ in range(ncmds):
        need(at + 8 <= len(commands), "Missing Mach-O command")
        cmd, n = struct.unpack_from("<II", commands, at)
        need(8 <= n <= len(commands) - at and n % 8 == 0, "Invalid Mach-O command size")
        data = commands[at:at+n]
        at += n
        if cmd in LOAD_DYLIB:
            deps.append(command_name(data, 24))
        elif cmd == 0xD:  # LC_ID_DYLIB
            ids.append(command_name(data, 24))
        elif cmd == 0xE:  # LC_LOAD_DYLINKER
            need(command_name(data, 12) == "/usr/lib/dyld", "Non-system dynamic linker")
            linkers.append(True)
        elif cmd == 0x32:  # LC_BUILD_VERSION; platform 1 is macOS, not Catalyst
            need(n >= 24, "Truncated LC_BUILD_VERSION")
            platform, minimum, _, tools = struct.unpack_from("<4I", data, 8)
            need(platform == 1 and 24 + tools * 8 == n, "Unexpected Mach-O platform/build tools")
            minimums.append(unpack_os(minimum))
        elif cmd == 0x24:  # LC_VERSION_MIN_MACOSX, legacy format
            need(n == 16, "Invalid LC_VERSION_MIN_MACOSX")
            minimums.append(unpack_os(struct.unpack_from("<I", data, 8)[0]))
        elif (cmd in {0xF, 0x10, 0x11, 0x12, 0x13, 0x15, 0x8000001C, 0x27, 0x25,
                      0x2F, 0x30, 0x80000035}
              or (cmd & 0x80000000 and cmd not in {0x80000022, 0x80000028, 0x80000033, 0x80000034})):
            raise ValueError(f"Unsupported dylib search/alternate platform command {cmd:#x}: {p.name}")
    need(at == len(commands), "Mach-O load command count mismatch")
    need(len(minimums) == 1 and minimums[0] >= (10, 0, 0), "Missing macOS deployment target")
    need(len(ids) == (1 if role == MH_DYLIB else 0), "Unexpected Mach-O library ID count")
    need(len(linkers) == (1 if role == MH_EXECUTE else 0), "Unexpected Mach-O dynamic linker count")
    if ids:
        need(ids[0] in {"@rpath/" + p.name, "@loader_path/" + p.name},
             f"Nonlocal or unexpected library ID: {ids[0]}")
    return role, deps, minimums[0]


def local_link(loader, ref):
    if ref.startswith(("/System/Library/Frameworks/", "/usr/lib/")):
        keypath(ref.lstrip("/"))
        return None
    need(ref.startswith("@loader_path/"), f"Unrelocated dependency in {loader}: {ref}")
    rel = ref.removeprefix("@loader_path/")
    need(rel and all(p not in {"", "."} and BASIC_PATH.fullmatch(p) for p in rel.split("/")),
         f"Malformed loader link in {loader}: {ref}")
    atoms = rel.split("/")
    depth = 0
    while depth < len(atoms) and atoms[depth] == "..":
        depth += 1
    need(depth + 1 < len(loader.split("/")) and ".." not in atoms[depth:],
         f"Dependency escapes Frameworks: {loader} -> {ref}")
    dest = posixpath.normpath(posixpath.join(posixpath.dirname(loader), rel))
    need(dest.startswith(FRAMEWORKS), f"Dependency escapes Frameworks: {loader} -> {ref}")
    return keypath(dest)


def inventory(root, *, bundle=True):
    need(root.is_dir() and (not bundle or root.name.endswith(".app")) and not root.is_symlink(),
         "Use a staged non-symlink .app")
    names = {}
    folded = set()
    stack = [root]
    while stack:
        directory = stack.pop()
        for p in directory.iterdir():
            name = keypath(p.relative_to(root).as_posix())
            lower = name.casefold()
            need(lower not in folded and len(folded) < 30000, f"Duplicate/crowded bundle: {name}")
            folded.add(lower)
            mode = p.lstat().st_mode
            if stat.S_ISDIR(mode):
                stack.append(p)
            else:
                need(stat.S_ISREG(mode), f"Not a regular staged bundle file: {name}")
                names[name] = p
    return names


def audit(app, source_root, lock):
    need(os.name == "posix", "Use a Mac or Linux POSIX file system to verify executable modes")
    fmt = lock.get("format") if isinstance(lock, dict) else None
    need(type(fmt) is int and fmt in {1, 2}, "Unknown inventory format")
    fields(lock, "format version arch minimum_macos sources files dynamic_roots"
           + (" build_inputs" if fmt == 2 else ""), "distribution lock")
    arch = lock["arch"]
    need(isinstance(arch, str) and arch in ARCH, "Invalid architecture lock")
    app_version = version(lock["version"], SEMVER)
    minimum = version(lock["minimum_macos"], OSVER)
    need(minimum >= ((11, 0, 0) if arch == "arm64" else (10, 0, 0)),
         "Advertised minimum macOS cannot run the chosen architecture")
    physical = inventory(app)
    locked = lock["files"]
    need(isinstance(locked, dict) and set(physical) == set(locked),
         "File inventory differs from the version-controlled distribution lock")
    verify_sources(source_root, lock["sources"])
    machos, components, hints = {}, set(), []
    for name, p in sorted(physical.items()):
        item = fields(locked[name], "sha256 source", f"{name} file")
        verify_hash(p, item["sha256"])
        source = item["source"]
        need(isinstance(source, str) and source in lock["sources"], f"Unmapped source: {name}")
        components.add(source)
        result = binary(p, arch)
        if result:
            need(result[2] <= minimum, f"{name} needs newer macOS than advertised: {result[2]}")
            machos[name] = result
        elif p.stat().st_mode & 0o111:
            raise ValueError(f"Non-Mach-O executable is out of this profile: {name}")
        check_runtime_config(name, p, physical)
        if result and has_local_prefix(p):
            hints.append(name)
    build_only = source_closure(lock["sources"], components, lock.get("build_inputs", {}))
    need(PLIST in physical and RECEIPT in physical, "Missing release plist or runtime receipt")
    props = plistlib.loads(physical[PLIST].read_bytes())
    need(type(props) is dict and "LSEnvironment" not in props,
         "Bundle must not inject developer environment")
    need(physical[RECEIPT].stat().st_size <= 4096, "Runtime receipt too large")
    marker = json.loads(physical[RECEIPT].read_text(encoding="utf-8"), object_pairs_hook=unique)
    need(marker == {"schema": "fio-macos-runtime-closure-v1", "version": lock["version"],
                    "architecture": arch, "libmpv": MPV},
         "Runtime receipt and release lock disagree")
    need(props.get("CFBundlePackageType") == "APPL"
         and props.get("CFBundleIdentifier") == "io.github.nowalski.Fio", "Unexpected app identity")
    need(version(props.get("CFBundleShortVersionString"), SEMVER) == app_version
         and version(props.get("CFBundleVersion"), SEMVER) == app_version
         and version(props.get("LSMinimumSystemVersion"), OSVER) == minimum,
         "App plist and release lock disagree")
    exe = MACOS + "FioPlayer"
    need(props.get("CFBundleExecutable") == "FioPlayer"
         and machos.get(exe, (None,))[0] == MH_EXECUTE
         and physical[exe].stat().st_mode & 0o111,
         "FioPlayer entry point is missing or is not executable native code")
    need(exe not in hints, "App embeds a Homebrew runtime prefix")
    late = lock["dynamic_roots"]
    need(isinstance(late, list) and all(isinstance(name, str) for name in late)
         and len(late) == len(set(late)) and MPV in late,
         "Explicit dynamic roots must include bundled libmpv")
    need(machos.get(MPV, (None,))[0] == MH_DYLIB, "Bundled libmpv is missing")
    need(all(name in machos and name.startswith(FRAMEWORKS) for name in late),
         "Invalid late-loaded module root")
    need(all(not name.endswith((".cache", ".conf")) for name in hints),
         "An app-local runtime cache/config references Homebrew")
    need(set(machos).issubset({exe} | {n for n in physical if n.startswith(FRAMEWORKS)}),
         "Unexpected Mach-O location")
    need(all(name == exe or moc[0] != MH_EXECUTE for name, moc in machos.items()),
         "Unreviewed extra executable")
    need(all((p := physical.get(RESOURCE_ROOT + n)) is not None
             and 0 < p.stat().st_size <= (8 << 20) and p.read_text(encoding="utf-8").strip()
             for n in ("LICENSE", "THIRD-PARTY-LICENSES.txt")),
         "Missing shipped license notes")
    reached, todo = set(), [exe, *late]
    while todo:
        name = todo.pop()
        if name in reached:
            continue
        reached.add(name)
        for ref in machos[name][1]:
            dest = local_link(name, ref)
            if dest is not None:
                need(machos.get(dest, (None,))[0] == MH_DYLIB,
                     f"Missing or non-dylib dependency: {name} -> {dest}")
                todo.append(dest)
    need(reached == set(machos), "Unmapped or unreachable bundled Mach-O")
    return {"status": "static-only", "receipt": marker["schema"], "version": lock["version"], "arch": arch,
            "minimum_macos": lock["minimum_macos"], "files": len(physical), "images": len(machos),
            "components": len(components), "build_only_components": sorted(build_only), "prefix_hints_in_dylibs": hints,
            "requires_native_finder_test_signing_notarization_and_source_review": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("source_root", type=Path)
    args = parser.parse_args()
    try:
        need(args.manifest.stat().st_size <= 8 << 20, "Manifest too large")
        need(args.source_root.is_dir() and not args.source_root.is_symlink(), "Missing source root")
        lock = json.loads(args.manifest.read_text(encoding="utf-8"), object_pairs_hook=unique)
        print(json.dumps(audit(args.app, args.source_root, lock), indent=2, sort_keys=True))
    except (OSError, plistlib.InvalidFileException, ValueError, KeyError, TypeError) as e:
        parser.exit(1, "Fio bundle audit blocked: " + str(e) + "\n")


if __name__ == "__main__":
    main()

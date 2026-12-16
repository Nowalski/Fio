"""Plan Mach-O relinking for a fresh staged Apple Silicon Fio.app.

Read-only. Never call install_name_tool, codesign, a package manager or dyld.
Run the distribution auditor on the changed app separately.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import posixpath
import struct

ARM64, MACOS = 0x0100000C, 1
MH_EXECUTE, MH_DYLIB, MH_BUNDLE = 2, 6, 8
LOADS = {0xC, 0x20, 0x80000018, 0x8000001F, 0x80000023}
SUPPORTED_HIGH = LOADS | {0x8000001C, 0x80000022, 0x80000028, 0x80000033, 0x80000034}
UNSUPPORTED_DRIVERS = {0xF, 0x10, 0x11, 0x12, 0x13, 0x15, 0x25, 0x27, 0x2F, 0x30}
MAGIC = b"\xcf\xfa\xed\xfe"
OTHER_MACHO = {b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe", b"\xfe\xed\xfa\xce",
               b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca", b"\xca\xfe\xba\xbf", b"\xbf\xba\xfe\xca"}
ENGINE = "Contents/Frameworks/libmpv.2.dylib"
MAIN = "Contents/MacOS/FioPlayer"
FRAMEWORKS = "Contents/Frameworks/"


def need(ok, msg):
    if not ok:
        raise ValueError(msg)


def cname(data, header_len):
    need(len(data) >= header_len + 2, "Truncated install name")
    offset, = struct.unpack_from("<I", data, 8)
    need(header_len <= offset < len(data), "Bad install-name offset")
    name, sep, rest = data[offset:].partition(b"\0")
    need(name and sep and not any(rest) and all(32 <= c < 127 for c in name),
         "Noncanonical install name")
    return name.decode("ascii")


def macho(path):
    with path.open("rb") as f:
        h = f.read(32)
        if h[:4] != MAGIC:
            need(h[:4] not in OTHER_MACHO, f"Only thin arm64: {path.name}")
            return None
        need(len(h) == 32, "Truncated Mach-O")
        _, cpu, subtype, role, count, length, _, _ = struct.unpack("<8I", h)
        need(cpu == ARM64 and subtype & 0xFFFFFF == 0, f"Only baseline arm64: {path.name}")
        need(role in {MH_EXECUTE, MH_DYLIB, MH_BUNDLE}, f"Unexpected file type: {path.name}")
        need(0 < count <= 8192 and count * 8 <= length <= 32 << 20, "Malformed load command block")
        data = f.read(length)
        need(len(data) == length, "Truncated load command block")
    offset = 0
    deps, ids, paths, min_os = [], [], [], []
    for _ in range(count):
        need(offset + 8 <= length, "Truncated load command")
        cmd, size = struct.unpack_from("<II", data, offset)
        need(8 <= size <= length - offset and size % 8 == 0, "Bad load command size")
        payload = data[offset:offset+size]
        offset += size
        need(cmd not in UNSUPPORTED_DRIVERS and (cmd & 0x80000000 == 0 or cmd in SUPPORTED_HIGH),
             f"Unsupported load command {cmd:#x}")
        if cmd in LOADS:
            deps.append(cname(payload, 24))
        elif cmd == 0xD:
            ids.append(cname(payload, 24))
        elif cmd == 0x8000001C:
            paths.append(cname(payload, 12))
        elif cmd == 0x32:
            need(size >= 24, "Malformed platform metadata")
            platform, baseline, _, tools = struct.unpack_from("<4I", payload, 8)
            need(platform == MACOS and size == 24 + tools * 8, "Not target macOS")
            min_os.append((baseline >> 16, baseline >> 8 & 255, baseline & 255))
    need(offset == length and len(min_os) == 1 and len(ids) == (1 if role == MH_DYLIB else 0)
         and len(set(paths)) == len(paths), "Incomplete or ambiguous Mach-O metadata")
    return {"name": ids[0] if ids else None, "deps": deps, "rpaths": paths,
            "filetype": role, "minimum": min_os[0]}


def system_dep(link):
    if link.startswith(("/usr/lib/", "/System/Library/Frameworks/")):
        need(posixpath.normpath(link) == link and not link.endswith("/"),
             f"Noncanonical system reference {link}")
        return True
    return False


def staged_paths(app):
    need(app.is_dir() and app.name.endswith(".app") and not app.is_symlink(), "Use a staged app")
    result = {}
    folded = set()
    pending = [app]
    while pending:
        parent = pending.pop()
        for p in sorted(parent.iterdir()):
            name = p.relative_to(app).as_posix()
            need(not p.is_symlink() and name.casefold() not in folded and len(folded) < 30000,
                 f"Symlink/case-alias/crowded staging tree: {name}")
            folded.add(name.casefold())
            if p.is_dir():
                pending.append(p)
                continue
            need(p.is_file(), f"Not a regular staged file: {name}")
            image = macho(p)
            if image:
                with p.open("rb") as f:
                    image["sha256"] = hashlib.file_digest(f, "sha256").hexdigest()
                result[name] = image
    return result


def planned_link(owner, dependency, by_id, images, prefix):
    if dependency.startswith("@loader_path/"):
        path = posixpath.normpath(posixpath.join(posixpath.dirname(owner),
                                                dependency.removeprefix("@loader_path/")))
        need(path.startswith(FRAMEWORKS), f"Loader path leaves Frameworks: {owner} -> {dependency}")
    else:
        need(dependency in by_id, f"Unresolved dependency: {owner} -> {dependency}")
        path = by_id[dependency]
    need(images.get(path, {}).get("filetype") == MH_DYLIB,
         f"Dependency is not a staged dylib: {owner} -> {dependency} -> {path}")
    if dependency.startswith("/"):
        need(dependency.startswith(prefix + "/"),
             f"Dependency did not come from the pinned prefix: {dependency}")
    return path


def plan(app, audited_prefix, dynamic_modules=()):
    prefix = str(audited_prefix)
    need(prefix.startswith("/") and posixpath.normpath(prefix) == prefix and
         prefix != "/" and not prefix.startswith(("/opt/homebrew", "/usr/local", "/System", "/usr/lib")),
         "Use the absolute, isolated build prefix, not Homebrew or a system directory")
    images = staged_paths(app)
    need(images.get(MAIN, {}).get("filetype") == MH_EXECUTE, "Missing native FioPlayer")
    need(images.get(ENGINE, {}).get("filetype") == MH_DYLIB, "Missing the explicitly dlopened libmpv")
    names = {}
    for path, info in images.items():
        need((path == MAIN) == (info["filetype"] == MH_EXECUTE) and
             (path == MAIN or path.startswith(FRAMEWORKS)), f"Unexpected nested code: {path}")
        ident = info["name"]
        if ident is not None:
            need(ident.startswith(prefix + "/") or
                 ident in {"@rpath/" + PurePosixPath(path).name, "@loader_path/" + PurePosixPath(path).name},
                 f"Unapproved library ID: {ident}")
            if not ident.startswith("@loader_path/"):
                need(ident not in names, f"Ambiguous original dylib identity: {ident}")
                names[ident] = path
    for module in dynamic_modules:
        need(module.startswith(FRAMEWORKS) and module in images, f"Unknown dynamic module: {module}")
    edges, rows = {}, []
    for path, info in sorted(images.items()):
        substitutions, children = {}, set()
        for dependency in info["deps"]:
            if system_dep(dependency):
                continue
            child = planned_link(path, dependency, names, images, prefix)
            children.add(child)
            new = "@loader_path/" + posixpath.relpath(child, posixpath.dirname(path))
            if dependency != new:
                substitutions[dependency] = new
        edges[path] = children
        new_id = "@rpath/" + PurePosixPath(path).name if info["name"] is not None else None
        rows.append({"image": path, "sha256_before": info["sha256"],
                     "changes": dict(sorted(substitutions.items())), "remove_rpaths": info["rpaths"],
                     "id": new_id if new_id != info["name"] else None})
    done, todo = set(), [MAIN, ENGINE, *dynamic_modules]
    while todo:
        path = todo.pop()
        if path not in done:
            done.add(path)
            todo.extend(edges[path])
    need(done == set(images), "Unreachable bundled code was not listed as an expected dynamic input")
    maximum = max(v["minimum"] for v in images.values())
    return {"format": "fio-macos-relocation-plan-v1", "status": "read-only-plan-not-applied",
            "minimum_macos": ".".join(str(n) for n in maximum), "architecture": "arm64",
            "plan": rows}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("--isolated-prefix", required=True)
    parser.add_argument("--module", action="append", default=[])
    args = parser.parse_args()
    try:
        print(json.dumps(plan(args.app, args.isolated_prefix, args.module), indent=2))
    except (OSError, ValueError) as error:
        parser.exit(1, f"Fio relocation plan blocked: {error}\n")


if __name__ == "__main__":
    main()

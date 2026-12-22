"""Package Fio for Debian 13 amd64; never installs, uploads or changes defaults."""
from __future__ import annotations

import argparse
import ctypes
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
APP = "io.github.Nowalski.Fio"
TARGET = "x86_64-unknown-linux-gnu"
RUST_LIBRARY_NOTICE = "RUST-STANDARD-LIBRARY-COPYRIGHT.html.gz"
RUST_LIBRARY_ORIGIN = "RUST-STANDARD-LIBRARY-BUILD.txt"


def output(*args):
    return subprocess.check_output(args, text=True, cwd=ROOT).strip()


def rust_library_inputs():
    """Use the same rustc for provenance and Cargo's release build."""
    env = os.environ.copy()
    rustc = env.get("RUSTC") or env.get("CARGO_BUILD_RUSTC") or "rustc"
    env["RUSTC"] = shutil.which(rustc) or rustc
    identity = output(env["RUSTC"], "-vV")
    match = re.search(r"^commit-hash: ([a-f0-9]{40})$", identity, re.MULTILINE)
    if not match:
        raise SystemExit("A Rust compiler with verifiable source identity is required.")
    sysroot = Path(output(env["RUSTC"], "--print", "sysroot"))
    path = sysroot / "share/doc/rust/COPYRIGHT-library.html"
    try:
        contents = path.read_bytes()
    except OSError as exc:
        raise SystemExit("Official Rust standard-library copyright notice is missing. "
                         "Use an official Rust toolchain with COPYRIGHT-library.html.") from exc
    folded = contents.lower()
    if not all(marker in folded for marker in (b"<html", b"</html>", b"apache license",
                                               b"permission is hereby granted")):
        raise SystemExit("Rust standard-library copyright notice is incomplete.")
    return env, identity, match.group(1), contents


def verify_rust_library_identity(binary, compiler_commit):
    # Official Rust prebuilt std embeds canonical /rustc/<commit>/ paths.
    # An overridden/mismatched sysroot must not silently inherit our notice.
    commits = set(re.findall(rb"/rustc/([a-f0-9]{40})/library/(?:std|core|alloc)/",
                             binary.read_bytes()))
    if commits != {compiler_commit.encode("ascii")}:
        raise SystemExit("Executable Rust standard-library identity does not match the selected "
                         "compiler; rebuild with the official compiler and matching sysroot.")


def stage_rust_library_notices(doc, identity, contents):
    # This is the toolchain's unmodified, complete standard-library notice.
    # Compress it deterministically without stripping HTML license sections.
    (doc / RUST_LIBRARY_NOTICE).write_bytes(gzip.compress(contents, compresslevel=9, mtime=0))
    digest = hashlib.sha256(contents).hexdigest()
    (doc / RUST_LIBRARY_ORIGIN).write_text(
        "Rust standard library attribution taken from the selected official Rust toolchain.\n"
        f"{identity}\n\nSHA-256 (uncompressed {RUST_LIBRARY_NOTICE.removesuffix('.gz')}): {digest}\n",
        encoding="utf-8",
        newline="\n",
    )


LINUX_RUNTIME = ("This package does not ship libmpv, FFmpeg, GTK or system libraries. "
                 "Those are installed by the Linux distribution under their respective licenses.")


def notices(metadata, runtime=LINUX_RUNTIME, license_file="COPYING"):
    text = [f"Fio Player · GPL-3.0-or-later\nSee {license_file} for the full license.",
            runtime,
            "Rust compiler/runtime provenance and standard-library notices are recorded in "
            f"{RUST_LIBRARY_ORIGIN} and {RUST_LIBRARY_NOTICE}.",
            "The following dependency notices come from this build's Cargo sources."]
    for item in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if not item.get("source"):
            continue
        directory = Path(item["manifest_path"]).parent
        text.append(f"--- {item['name']} {item['version']} · {item.get('license') or 'See license files'} ---")
        paths = sorted(f for f in directory.iterdir() if f.is_file() and
                       f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
        if item.get("license_file"):
            paths.append(directory / item["license_file"])
        if not paths:
            raise SystemExit(f"No notice located for {item['name']}; review before packaging.")
        for f in dict.fromkeys(paths):
            text.append(f.read_text(encoding="utf-8", errors="replace"))
    return "\n\n".join(text) + "\n"


def package(stable):
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise SystemExit("Build this package on Debian 13 x86_64.")
    os_release = platform.freedesktop_os_release()
    if stable and (os_release.get("ID"), os_release.get("VERSION_ID")) != ("debian", "13"):
        raise SystemExit("Stable packages must be built on Debian 13, not just any 64-bit Linux.")
    if "FIO_NIGHTLY_BUILD" in os.environ:
        raise SystemExit("This recipe is for the stable release line only.")
    if stable and output("git", "status", "--porcelain"):
        raise SystemExit("Stable package requires a clean committed tree.")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise SystemExit("Bad release version")
    package_version = version if stable else version + "~preview1"
    mpv_version = ctypes.CDLL("libmpv.so.2").mpv_client_api_version()
    if mpv_version >> 16 != 2 or mpv_version & 65535 < 3:
        raise SystemExit("libmpv client API 2.3+ is required.")
    os.environ.setdefault("SOURCE_DATE_EPOCH", "0")
    executable = "FioPlayer"
    build_env, rust_identity, rust_commit, rust_notice = rust_library_inputs()
    subprocess.run(["cargo", "build", "--release", "--locked", "--bin", executable,
                    "--target", TARGET], check=True, cwd=ROOT, env=build_env)
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1",
                                 "--filter-platform", TARGET))
    binary = Path(metadata["target_directory"]) / TARGET / "release" / executable
    verify_rust_library_identity(binary, rust_commit)
    glibc = [tuple(map(int, entry.split("."))) for entry in
             re.findall(r"GLIBC_([0-9]+(?:\.[0-9]+)+)", output("objdump", "-T", binary))]
    if not glibc or max(glibc) > (2, 41):
        raise SystemExit("Unsupported glibc ABI. Rebuild on stock Debian 13.")
    print("Required glibc symbol floor:", ".".join(map(str, max(glibc))))
    if output(binary, "--version") != f"Fio {version}":
        raise SystemExit("Embedded version does not match the package.")
    output_dir = ROOT / "dist"
    output_dir.mkdir(exist_ok=True)
    dest = output_dir / f"fio-player_{package_version}_amd64.deb"
    if dest.exists():
        raise SystemExit(f"Refusing to replace {dest.name}. Move the previous package first.")
    with tempfile.TemporaryDirectory(prefix="fio-linux-") as tmp:
        stage = Path(tmp) / "root"
        app = stage / "usr/bin/fio-player"
        desktop = stage / "usr/share/applications" / f"{APP}.desktop"
        icon = stage / "usr/share/icons/hicolor/scalable/apps" / f"{APP}.svg"
        doc = stage / "usr/share/doc/fio-player"
        metainfo = stage / "usr/share/metainfo" / f"{APP}.metainfo.xml"
        control = stage / "DEBIAN/control"
        for directory in [app.parent, desktop.parent, icon.parent, doc, metainfo.parent,
                          control.parent]:
            directory.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(binary, app)
        app.chmod(0o755)
        # A source archive can originate in a Windows checkout. A .desktop
        # file must use LF even if that checkout had a CRLF policy.
        desktop.write_text((ROOT / "installer/linux" / desktop.name).read_text(encoding="utf-8"),
                           encoding="utf-8", newline="\n")
        subprocess.run(["desktop-file-validate", desktop], check=True)
        shutil.copyfile(ROOT / "site/favicon.svg", icon)
        shutil.copyfile(ROOT / "LICENSE", doc / "COPYING")
        shutil.copyfile(ROOT / "docs/linux.md", doc / "README.md")
        (doc / "copyright").write_text(notices(metadata), encoding="utf-8")
        stage_rust_library_notices(doc, rust_identity, rust_notice)
        # Software centres read the AppStream file; dates come from the
        # commit so rebuilds match.
        released = output("git", "log", "-1", "--format=%cs")
        metainfo.write_text(
            (ROOT / "installer/linux" / metainfo.name).read_text(encoding="utf-8")
            .replace("@VERSION@", package_version).replace("@DATE@", released),
            encoding="utf-8", newline="\n")
        if shutil.which("appstreamcli"):
            subprocess.run(["appstreamcli", "validate", "--no-net", "--pedantic", metainfo],
                           check=True)
        # Debian policy wants a changelog; a native package names it changelog.gz.
        with open(doc / "changelog.gz", "wb") as raw, gzip.GzipFile(
                filename="", mode="wb", fileobj=raw, compresslevel=9, mtime=0) as packed:
            packed.write((ROOT / "CHANGELOG.md").read_bytes())
        payload = sorted(p for p in stage.rglob("*")
                         if p.is_file() and p.relative_to(stage).parts[0] != "DEBIAN")
        for path in payload:
            if path != app:
                path.chmod(0o644)
        # md5sums lets dpkg --verify and debsums check the installed files.
        md5sums = stage / "DEBIAN/md5sums"
        md5sums.write_text("".join(
            f"{hashlib.md5(p.read_bytes()).hexdigest()}  {p.relative_to(stage).as_posix()}\n"
            for p in payload), encoding="utf-8")
        md5sums.chmod(0o644)
        installed_kib = sum(-(-p.stat().st_size // 1024) for p in payload) + len(
            {p.parent for p in payload})
        control.write_text(
            "Package: fio-player\n"
            f"Version: {package_version}\n"
            "Architecture: amd64\n"
            f"Installed-Size: {installed_kib}\n"
            "Section: video\nPriority: optional\n"
            "Maintainer: Fio contributors <21989757+Nowalski@users.noreply.github.com>\n"
            "Homepage: https://nowalski.github.io/Fio/\n"
            "Depends: libc6 (>= 2.41), libgcc-s1, libgtk-3-0t64 (>= 3.24), "
            "libglib2.0-0t64, libcairo2, libgl1, libegl1, libmpv2 (>= 0.38), adwaita-icon-theme, librsvg2-common\n"
            "Recommends: libcurl4t64\n"
            "Description: Local-first desktop media player\n"
            " Watch local video, play music and direct HTTP(S) media, select tracks,\n"
            " jump to chapters and keep bookmarks for each local video.\n")
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", stage, dest],
                       check=True)
    checksum = hashlib.sha256(dest.read_bytes()).hexdigest()
    dest.with_suffix(".deb.sha256").write_text(f"{checksum}  {dest.name}\n")
    print(f"{checksum}  {dest.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stable", action="store_true", help="Package a clean release checkout")
    package(parser.parse_args().stable)

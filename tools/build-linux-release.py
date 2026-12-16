"""Package Fio for Debian 13 amd64; never installs, uploads or changes defaults."""
from __future__ import annotations

import argparse
import ctypes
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


def output(*args):
    return subprocess.check_output(args, text=True, cwd=ROOT).strip()


def notices(metadata):
    text = ["Fio Player · GPL-3.0-or-later\nSee COPYING for the full license.",
            "This package does not ship libmpv, FFmpeg, GTK or system libraries. "
            "Those are installed by the Linux distribution under their respective licenses.",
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
    subprocess.run(["cargo", "build", "--release", "--locked", "--bin", executable,
                    "--target", TARGET], check=True, cwd=ROOT)
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1",
                                 "--filter-platform", TARGET))
    binary = Path(metadata["target_directory"]) / TARGET / "release" / executable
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
        control = stage / "DEBIAN/control"
        for directory in [app.parent, desktop.parent, icon.parent, doc, control.parent]:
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
        (doc / "copyright").write_text(notices(metadata))
        control.write_text(
            "Package: fio-player\n"
            f"Version: {package_version}\n"
            "Architecture: amd64\n"
            "Section: video\nPriority: optional\n"
            "Maintainer: Fio contributors <21989757+Nowalski@users.noreply.github.com>\n"
            "Homepage: https://nowalski.github.io/Fio/\n"
            "Depends: libc6 (>= 2.41), libgcc-s1, libgtk-3-0t64 (>= 3.24), "
            "libglib2.0-0t64, libcairo2, libgl1, libegl1, libmpv2 (>= 0.38), adwaita-icon-theme, librsvg2-common\n"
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

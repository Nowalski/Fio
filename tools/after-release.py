#!/usr/bin/env python3
"""Bring Main up to date after stable release VERSION is published.

Run from the repository root by the "Update downloads and homepage" workflow:

  python3 tools/after-release.py 0.1.9

- README.md and site/index.html: download, checksum, source and release-note
  links (and the "Get Fio" / "Version" labels) point at VERSION. With
  --no-deb the Debian package links stay on the last release that has one.
- CHANGELOG.md: a "## Unreleased" section becomes "## VERSION" if the release
  has no heading of its own yet, and a fresh "## Unreleased" is started.
- Cargo.toml / Cargo.lock: if Main is still at VERSION, the patch number goes
  up by one so the next Build release makes nightlies of the next version.

Every change is idempotent: running it twice changes nothing the second time.
Prose such as "New in VERSION" is left alone; that is written by hand.
"""
import re
import sys
from pathlib import Path

SEMVER = r"[0-9]+\.[0-9]+\.[0-9]+"


def links(text: str, v: str, deb: bool = True) -> str:
    rules = [
        (rf"releases/download/v{SEMVER}/(?!fio-player_)", f"releases/download/v{v}/"),
        (rf"releases/tag/v{SEMVER}(?=[\")\s])", f"releases/tag/v{v}"),
        (rf"Fio-{SEMVER}-(Setup-x64\.msi|win64-Portable\.zip|SHA256SUMS\.txt|Corresponding-Source\.zip)",
         rf"Fio-{v}-\1"),
        (rf"\| Get Fio {SEMVER} \|", f"| Get Fio {v} |"),
        (rf'<p class="eyebrow">Version {SEMVER}</p>', f'<p class="eyebrow">Version {v}</p>'),
    ]
    if deb:
        rules += [
            (rf"releases/download/v{SEMVER}/(?=fio-player_)", f"releases/download/v{v}/"),
            (rf"fio-player_{SEMVER}_amd64\.deb", f"fio-player_{v}_amd64.deb"),
        ]
    for pattern, repl in rules:
        text = re.sub(pattern, repl, text)
    return text


def changelog(text: str, v: str) -> str:
    if not re.search(rf"(?m)^## {re.escape(v)}\b", text):
        text = re.sub(r"(?m)^## Unreleased\b", f"## {v}", text, count=1)
    if not re.search(r"(?m)^## Unreleased\b", text):
        text = re.sub(r"(?m)^## ", "## Unreleased\n\n## ", text, count=1)
    return text


def bump(text: str, v: str, lock: bool) -> str:
    major, minor, patch = v.split(".")
    nxt = f"{major}.{minor}.{int(patch) + 1}"
    if lock:
        return re.sub(rf'(name = "fio-player"\nversion = "){re.escape(v)}"', rf'\g<1>{nxt}"', text)
    return re.sub(rf'(?m)^version = "{re.escape(v)}"', f'version = "{nxt}"', text, count=1)


def main() -> int:
    args = sys.argv[1:]
    deb = "--no-deb" not in args
    args = [a for a in args if a != "--no-deb"]
    if len(args) != 1 or not re.fullmatch(SEMVER, args[0]):
        print("usage: after-release.py MAJOR.MINOR.PATCH [--no-deb]", file=sys.stderr)
        return 2
    v = args[0]
    # Never move the download links back to an older release.
    linked = re.findall(rf"releases/download/v({SEMVER})/", Path("README.md").read_text(encoding="utf-8"))
    as_tuple = lambda x: tuple(map(int, x.split(".")))
    newest = max(linked, key=as_tuple, default=None)
    if newest and as_tuple(v) < as_tuple(newest):
        print(f"README already links {newest}, newer than {v}; nothing changed.", file=sys.stderr)
        return 1
    edits = {
        "README.md": lambda t: links(t, v, deb),
        "site/index.html": lambda t: links(t, v, deb),
        "CHANGELOG.md": lambda t: changelog(t, v),
        "Cargo.toml": lambda t: bump(t, v, lock=False),
        "Cargo.lock": lambda t: bump(t, v, lock=True),
    }
    for name, edit in edits.items():
        path = Path(name)
        old = path.read_text(encoding="utf-8")
        new = edit(old)
        if new != old:
            path.write_text(new, encoding="utf-8")
            print(f"updated {name}")
    toml = re.search(r'(?m)^version = "([^"]+)"', Path("Cargo.toml").read_text(encoding="utf-8")).group(1)
    lockv = re.search(r'name = "fio-player"\nversion = "([^"]+)"', Path("Cargo.lock").read_text(encoding="utf-8")).group(1)
    if toml != lockv:
        print(f"Cargo.toml ({toml}) and Cargo.lock ({lockv}) disagree", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())

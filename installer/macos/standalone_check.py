#!/usr/bin/env python3
"""Play the standalone Fio.app with Homebrew hidden.

Run with macOS's own /usr/bin/python3 after moving /opt/homebrew away, so
nothing can quietly load from it. The app is copied to a folder with spaces
and non-ASCII characters first. Uses the same marker probe and window smoke
gates as bundle.py. Keep this file compatible with Python 3.9.
"""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bundle  # noqa: E402


def run(*args, timeout=30):
    return subprocess.run([str(a) for a in args], check=True, stdout=subprocess.PIPE,
                          text=True, timeout=timeout).stdout.strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("clip", type=Path)
    parser.add_argument("version")
    args = parser.parse_args()
    if Path("/opt/homebrew").exists():
        raise SystemExit("Hide /opt/homebrew before this check.")
    home = Path(tempfile.mkdtemp(prefix="fio standalone ")) / "Program Files é"
    home.mkdir()
    app = home / args.app.name
    shutil.copytree(args.app, app, symlinks=True)
    exe = app / "Contents/MacOS/FioPlayer"
    run("codesign", "--verify", "--strict", "--deep", app)
    version = run(exe, "--version")
    if version != "Fio " + args.version:
        raise SystemExit(f"Version mismatch: {version}")
    evidence = {"version": args.version}
    probe = json.loads(run(exe, "--probe", args.fixture, timeout=25))
    bundle.validate_probe(probe)
    evidence["probe"] = probe
    print(json.dumps(probe), flush=True)
    for mode, options in (("default", []), ("software", ["--software"])):
        receipt = json.loads(run(exe, "--private", *options, "--smoke", args.clip))
        bundle.validate_draws(receipt, True)
        evidence[mode] = receipt
        print(mode, json.dumps(receipt), flush=True)
    # Finder hands files over as an event, not as an argument: open the clip
    # the way a double-click does, and require the same moving picture.
    receipt_file = home / "finder.json"
    run("open", "-n", "-W", "--stdout", receipt_file, "-a", app, args.clip,
        "--args", "--private", "--smoke", timeout=60)
    receipt = json.loads(receipt_file.read_text(encoding="utf-8"))
    bundle.validate_draws(receipt, True)
    evidence["finder"] = receipt
    print("finder", json.dumps(receipt), flush=True)
    print(json.dumps(evidence, indent=2))
    print("The standalone app played the checks without Homebrew.")


if __name__ == "__main__":
    main()

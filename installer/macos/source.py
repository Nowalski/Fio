#!/usr/bin/env python3
"""Collect the source of every Homebrew formula bundled in the standalone app.

Reads manifest.json from standalone.py and writes one zip with, for each
formula: its Homebrew recipe (the build instructions, including patches it
names) and the source archives, resources and patches Homebrew downloads to
build it. This is the corresponding source for the GPL and LGPL parts of the
macOS download. Fio's own source is in the release's Corresponding-Source zip.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile


def run(*args):
    return subprocess.run([str(a) for a in args], check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True).stdout


# GitLab has served bzip2 bytes for the .tar.gz URL. This exact Homebrew
# recipe has one source and no resources or patches. Keep its original pin.
FONTCONFIG_RECIPE = "eeaa2c4247365c60b9a7d8f9e4334f5f718021f250f447117bb0e539f5f48d30"
FONTCONFIG_SOURCE = "cecf4125622ed674d5630b6deaeff43e3695afe197bdcc560363a1820d858112"
MIRROR = ("https://github.com/Nowalski/Fio/releases/download/v0.1.18/"
          "Fio-0.1.18-macOS-arm64-Runtime-Source.zip")
MIRROR_SHA256 = "7a71f5332a9e6399f9d06d4cb9a517e1bec138e44a7bdfac48a23e094428d99b"


def recover_fontconfig(folder, recipe, output):
    if folder != "fontconfig-2.18.4" or hashlib.sha256(recipe.read_bytes()).hexdigest() != FONTCONFIG_RECIPE:
        return False
    with tempfile.TemporaryDirectory() as temp:
        archive = Path(temp) / "source.zip"
        run("curl", "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
            "--retry", "2", "--max-time", "180", "--output", archive, MIRROR)
        digest = hashlib.sha256()
        with archive.open("rb") as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(block)
        if digest.hexdigest() != MIRROR_SHA256:
            raise SystemExit("Unexpected macOS source bundle checksum")
        with zipfile.ZipFile(archive) as prior:
            member, = (n for n in prior.namelist()
                       if n.startswith(folder + "/") and n.endswith("--fontconfig-2.18.4.tar.gz"))
            data = prior.read(member)
        if hashlib.sha256(data).hexdigest() != FONTCONFIG_SOURCE:
            raise SystemExit("Unexpected fontconfig source checksum")
        output.writestr(member, data)
        print(f"Recovered {member} from {MIRROR} and verified the original Homebrew checksum")
        return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    manifest = json.loads(args.manifest.read_text())
    readme = [
        f"Sources of the libraries bundled in Fio {manifest['version']} for macOS (Apple Silicon).",
        "Each folder holds a Homebrew formula (the build recipe) and the files Homebrew",
        "downloads to build it from source. The app was built from Homebrew's prebuilt",
        "bottles of these exact formula versions; see formulas.json.",
        "",
    ]
    with zipfile.ZipFile(args.output, "w", zipfile.ZIP_DEFLATED, allowZip64=True) as z:
        for row in manifest["formulas"]:
            name = row["formula"]
            folder = f"{name}-{row['version']}"
            # Homebrew keeps the exact recipe it installed inside the keg.
            recipe = Path(run("brew", "--prefix").strip()) / "Cellar" / name / row["version"] / ".brew" / f"{name}.rb"
            z.write(recipe, f"{folder}/{name}.rb")
            readme.append(f"{name} {row['version']}  license: {row['license']}  {row['homepage']}")
            cache = Path(run("brew", "--cache").strip())
            before = set((cache / "downloads").glob("*"))
            try:
                run("brew", "fetch", "--build-from-source", "--retry", name)
            except subprocess.CalledProcessError as err:
                if recover_fontconfig(folder, recipe, z):
                    readme.append(f"  Verified source mirror {MIRROR} (archive SHA-256 {MIRROR_SHA256})")
                    continue
                raise SystemExit(f"Could not fetch the source of {name}:\n{err.output}")
            # The main source (an archive, or a checkout folder for git
            # sources) plus any resources and patches this fetch downloaded.
            main = Path(run("brew", "--cache", "--build-from-source", name).strip())
            found = [main] if main.exists() else []
            found += sorted(set((cache / "downloads").glob("*")) - before - {main.resolve()})
            if not found:
                raise SystemExit(f"No source found for {name} in {cache}")
            for path in dict.fromkeys(p.resolve() for p in found):
                if path.is_dir():
                    for f in sorted(path.rglob("*")):
                        if f.is_file() and ".git" not in f.relative_to(path).parts:
                            z.write(f, f"{folder}/{path.name}/{f.relative_to(path)}")
                elif not path.name.endswith(".incomplete"):
                    z.write(path, f"{folder}/{path.name}")
        z.writestr("formulas.json", json.dumps(manifest["formulas"], indent=2) + "\n")
        z.writestr("README.txt", "\n".join(readme) + "\n")
    print(f"Wrote {args.output} ({args.output.stat().st_size // 1048576} MiB)")


if __name__ == "__main__":
    main()

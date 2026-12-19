#!/usr/bin/env python3
"""Collect the source of every Homebrew formula bundled in the standalone app.

Reads manifest.json from standalone.py and writes one zip with, for each
formula: its Homebrew recipe (the build instructions, including patches it
names) and the source archives, resources and patches Homebrew downloads to
build it. This is the corresponding source for the GPL and LGPL parts of the
macOS download. Fio's own source is in the release's Corresponding-Source zip.
"""
import argparse
import json
from pathlib import Path
import subprocess
import zipfile


def run(*args):
    return subprocess.run([str(a) for a in args], check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True).stdout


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
            cache = Path(run("brew", "--cache").strip())
            before = set((cache / "downloads").glob("*"))
            try:
                run("brew", "fetch", "--build-from-source", "--retry", name)
            except subprocess.CalledProcessError as err:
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
            readme.append(f"{name} {row['version']}  license: {row['license']}  {row['homepage']}")
        z.writestr("formulas.json", json.dumps(manifest["formulas"], indent=2) + "\n")
        z.writestr("README.txt", "\n".join(readme) + "\n")
    print(f"Wrote {args.output} ({args.output.stat().st_size // 1048576} MiB)")


if __name__ == "__main__":
    main()

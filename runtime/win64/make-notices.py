"""Create the offline notice file from exact vendored and runtime source notices."""
from hashlib import sha256
from pathlib import Path
import argparse
import json
import re
import tomllib

def digest(path):
    return sha256(path.read_bytes()).hexdigest()

p=argparse.ArgumentParser()
p.add_argument("runtime_root",type=Path)
p.add_argument("--out",type=Path)
args=p.parse_args()
root=args.runtime_root
vendor=root/"cargo-vendor"
config=root/"config"
compiled=json.loads((config/"runtime-imports.json").read_text(encoding="utf-8"))
origin={r["source"] for r in compiled["files"].values()}
notice_dirs=sorted((config/"runtime-license-text").iterdir())
for source in origin-{"gcc","mingw-w64"}:
    assert any(p.name==source and any(p.iterdir()) for p in notice_dirs),source
entries=[]
supplements=Path(__file__).parent/"rust-notices"
apache=supplements/"APACHE-2.0.txt"
sigstore_license=supplements/"SIGSTORE-LICENSE.txt"
sigstore_revision="a8e4012003b7a8eb0de0f82ee6cf085723b1875f"
sigstore_names={"sigstore-bundle","sigstore-crypto","sigstore-merkle","sigstore-rekor",
                "sigstore-trust-root","sigstore-tsa","sigstore-types","sigstore-verify"}
for folder in notice_dirs:
    for file in sorted(folder.iterdir()):
        entries.append((f"Runtime: {folder.name}/{file.name}",file))
if origin&{"gcc","mingw-w64"}:
    source_dir=root/"compiler-sources"
    for expect in ("gcc-14_14.2.0-19.dsc","gcc-mingw-w64_27.dsc","mingw-w64_12.0.0-5.dsc"):
        assert (source_dir/expect).is_file(),expect
    for file in sorted((root/"compiler-notices").glob("*.txt")):
        entries.append((f"Debian distribution notice: {file.name}",file))
    assert len([x for x,_ in entries if x.startswith("Debian")])>=2
crates=0
missing=[]
for crate in sorted(vendor.iterdir()):
    if not crate.is_dir():
        continue
    path=crate/"Cargo.toml"
    data=tomllib.loads(path.read_text(encoding="utf-8"))["package"]
    license_file=data.get("license-file")
    names=[f for f in crate.iterdir()
        if f.is_file() and re.match(r"^(LICENSE|LICENCE|LICENSING|COPYRIGHT|COPYING|NOTICE|UNLICENSE)(?:[_.-].*|$)",f.name,re.I)]
    if license_file:
        actual=(crate/license_file).resolve()
        if actual.is_relative_to(crate.resolve()) and actual.is_file() and actual not in names:
            names.append(actual)
    # These registry tarballs omit an external license text. Bound the
    # supplemental notice to their exact recorded upstream source revision.
    if not names:
        commit = json.loads((crate/".cargo_vcs_info.json").read_text()).get("git",{}).get("sha1")
        if data["name"] in sigstore_names and data["version"]=="0.18.0" and commit==sigstore_revision:
            names=[sigstore_license]
        elif data["name"]=="cms" and data["version"]=="0.2.3" and commit=="5821a21553509dbd03eae593b0a1fad4e2083d4e":
            names=[crate/"README.md",apache]
        elif data["name"]=="r-efi" and data["version"]=="7.2.0" and commit=="c0371abfefa6e779867c378f62f750747e320ca9":
            names=[crate/"AUTHORS",apache]
        else:
            missing.append((crate.name,data.get("license","unknown")))
            continue
    if data["name"]=="aws-lc-sys":
        names.append(crate/"aws-lc"/"LICENSE")
    crates+=1
    for file in sorted(set(names)):
        entries.append((f"Locked Rust package: {crate.name}/{file.name}",file))
assert not missing, f"Unaccounted notice text: {missing}"
header=(
    "FIO PLAYER: THIRD-PARTY NOTICES\n\n"
    "Complete upstream notice texts for the shipped components and locked Rust source closure follow. "
    "Including the build-only dependency notices does not imply those crates are in the executable.\n"
    "The corresponding-source archive, exact runtime manifest and provenance are published with the release.\n"
)
path=args.out or config/"THIRD-PARTY-LICENSES.txt"
with path.open("wb") as out:
    out.write(header.encode("utf-8"))
    for label,file in entries:
        out.write(("\n"+"="*72+"\n"+label+"\nSHA-256 of original notice file: "+digest(file)+"\n"+"="*72+"\n").encode("utf-8"))
        out.write(file.read_bytes())
        out.write(b"\n")
print(f"{len(entries)} exact notice texts; {crates} locked crates.")

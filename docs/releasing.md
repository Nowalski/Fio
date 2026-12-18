# Releasing Fio

Releases are built on GitHub only when the maintainer starts them. Nothing
runs on a schedule or on a push, so no runner time is used between releases.
Both workflows run only for the owner account, on Main.

## 1. Get Main ready

- Set the version in `Cargo.toml` (and `Cargo.lock`) and rename the
  changelog's `## Unreleased` heading to `## <version> - <title>`. That section
  becomes the release notes.
- Merge it. The version must not have a tag or a release yet.

## 2. Build release (Actions → Build release → Run workflow)

From the latest Main commit, this builds:

| Asset | Where |
| --- | --- |
| Windows playback runtime | Ubuntu runner, from the pinned sources in `runtime/win64` (see [runtime-build.md](runtime-build.md)). Cached by the source lock, so it is only rebuilt when `runtime/win64` changes. The first build takes much longer than the rest. |
| `Fio-<v>-Setup-x64.msi`, `Fio-<v>-win64-Portable.zip`, `Fio-<v>-Corresponding-Source.zip` | Windows Server 2025 runner, with `tools/build-windows-release.ps1` and `tools/assemble-corresponding-source.ps1` |
| `fio-player_<v>_amd64.deb` | Debian 13 container, with `tools/build-linux-release.py --stable` (untick **linux** to skip) |

All of them, plus `Fio-<v>-SHA256SUMS.txt`, go into a **draft** release
`v<version>`. A draft is invisible to users and to the in-app updater. The run
summary lists the checksums.

## 3. Test the draft

Download the assets from the draft on the Releases page and test them as the
[platform release gates](platform-release-gates.md) describe: install the
MSI, run the portable ZIP, install the `.deb` on Debian 13. If something is
wrong, delete the draft, fix Main and build again.

## 4. Approve Windows release (Actions → Approve Windows release)

Enter only the **version** and leave **publish** ticked. The workflow:

1. reads the MSI from the draft, and refuses if Main has moved since the
   build (the signature names the source commit, so approve before merging
   anything else);
2. signs that exact MSI with the project's GitHub identity, as before;
3. verifies the signature, attaches it as `Fio-<v>-Setup-x64.msi.sigstore.json`,
   refreshes the checksums and publishes the draft as the latest release.

Untick **publish** to sign without publishing. Filling in the digest, size and
commit by hand still works for an MSI built elsewhere; then nothing is
uploaded.

## 5. After publishing

Check the public downloads against the checksums and try **Check for updates**
from the previous version. Then change the download links in `README.md` and
`site/index.html` to the new version and deploy `site/` to GitHub Pages.

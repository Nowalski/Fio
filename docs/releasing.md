# Releasing Fio

The owner starts the release workflows manually from `main`. Pull requests
also run validation and, for relevant changes, a standalone Mac build.
Those checks do not publish releases.

Fio has two Windows tracks that install side by side: **Fio Player**
(Stable) and **Fio Player Nightly**. In the app, More → Updates picks which
track to check.

## 1. Build release (Actions → Build release → Run workflow)

From the latest Main commit, for the version in `Cargo.toml`:

| Output | Where it goes |
| --- | --- |
| Nightly `Fio-<v>-nightly.<N>-Setup-x64.msi`, portable ZIP and corresponding source | Signed by **Approve Windows release** (called by this workflow) and published as the rolling pre-release `nightly`, replacing the previous one. The Nightly update track offers it at once. N counts up per version. |
| Stable `Fio-<v>-Setup-x64.msi`, portable ZIP, `fio-player_<v>_amd64.deb`, corresponding source | A private **draft** release `v<version>` with checksums, replacing an older draft of the same version. |
| Apple Silicon preview and matching runtime source | When the **macos** job succeeds, both Nightly and Stable include `Fio-<version>-macOS-arm64.zip` and `Fio-<version>-macOS-arm64-Runtime-Source.zip` for their respective versions. |

The Windows runtime is built from the pinned recipe in `runtime/win64` (see
[runtime-build.md](runtime-build.md)) and cached by its source lock, so only
the first run after a lock change is slow. The two Frame Lab demo clips are
drawn by `bench/last_light.py` in the same run and packaged beside the Windows
app. Untick **linux** to skip the Debian 13 package; the .deb links in step 4
then stay on the last release that has one. Both **linux** and **macos** default to enabled. A failed
optional Mac job can leave a release without its preview. Check the actual
asset lists before approval, including both Mac archives when offered.

The version in `Cargo.toml` must be unpublished. The homepage workflow in
step 4 normally advances it after a stable release.

## 2. Try the nightly

Try the Nightly on a disposable installation. Verify the exact Stable draft
against the [platform checks](platform-release-gates.md). Compare package
hashes, inspect the source bundles and check decoded frames. Keep `main` at
the build commit until approval. The signing job checks that it has not moved.

## 3. Approve Windows release (Actions → Approve Windows release)

Enter only the **version** from the draft, without the `v`, and leave **publish**
ticked. The workflow:

1. reads the MSI from the stable draft, and refuses if Main has moved since
   the build (the signature names the source commit, so approve before
   merging anything else, or build again);
2. signs that exact MSI with the project's GitHub identity;
3. verifies the signature, attaches it as `Fio-<v>-Setup-x64.msi.sigstore.json`,
   refreshes the checksums and publishes the draft as the latest release.

To give the release notes a title, rename the changelog's `## Unreleased`
heading to `## <version> - <title>` before **Build release**. Any change to
main after it makes Approve stop. Without a title the draft uses the
Unreleased section. Filling in the digest, size and commit by hand still
works for an MSI built elsewhere; then nothing is uploaded.

## 4. After publishing

Publishing also runs **Update downloads and homepage**
(`tools/after-release.py`). It commits one change to Main:

- the download, checksum, source and release-note links in `README.md` and
  `site/index.html` point at the new version;
- the changelog's `## Unreleased` section becomes `## <version>` (if you
  didn't title it yourself) and a fresh `## Unreleased` starts above it;
- the version in `Cargo.toml` and `Cargo.lock` goes up by one patch number,
  so the next **Build release** makes nightlies of the next version.

It checks that every link downloads without signing in, then pushes `site/`
to the `gh-pages` branch that GitHub Pages serves. The README badges need no
change: they read the latest stable and the latest nightly from GitHub. The
feature descriptions and screenshots need a separate review when controls change.

Check the public downloads against the checksums and try **Check for updates**
from the previous version.

Run **Update downloads and homepage** by hand from Main to redo this for a
published version, or with the version empty to deploy `site/` as it is, for a
site-only change.

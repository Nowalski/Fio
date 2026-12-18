# How Fio verifies and installs Windows updates

**More → Check for updates** reads the selected official GitHub release only on request. Private sessions do not make update requests. A portable copy can open the release page; it is never converted into an installed copy. Moving to a separate release track is an explicit choice, not an automatic replacement or rollback.

Installed Fio can download a package only if it has authenticated approval. After download and verification, **Install and close Fio** saves preferences, asks what to do with unsaved review notes if needed, and opens normal Windows Installer. Downloading never executes anything. Cancelling the update leaves playback and the current installation alone.

## What confers authority

- GitHub's release API provides hints about the version, size, commit and digest. The app never treats the API digest or an attached checksum text file as a publisher signature.
- For public builds, Fio downloads the bounded `Fio-<version>-Setup-x64.msi.sigstore.json` companion from that same official GitHub release. It verifies the Sigstore v0.3 bundle against the official Sigstore trust roots included in the pinned Rust verifier. The expected issuer is GitHub Actions. The signing certificate must be from the exact public Fio repository and owner IDs, the allowlisted workflow on Main, the expected source commit, a GitHub-hosted runner and a manual dispatch.
- The signed, transparency-logged predicate binds that source commit to the expected track, version, tag, Windows x64 installer name, exact size and SHA-256. The locally verified bytes and matching Windows Installer product/track are checked again before launch. A missing or invalid attestation leaves the release page as the manual option.
- The existing optional Ed25519 feed remains separate. A configured feed that fails verification is not silently retried as an unsigned release.
- This is release authentication, not Windows Authenticode. Treat unexpected publisher prompts as Windows prompts, not as an indication that Fio disabled signature checks.

## Approve an exact release

The usual route is two manual workflows, described in [Releasing Fio](releasing.md): **Build release** makes a draft from Main, and after testing, **Approve Windows release** with only the version signs the draft's MSI, attaches the bundle and publishes. The steps below are what those workflows do, and still work by hand.

1. Build and verify the portable and MSI artifacts, preserve their matching source, and compute the MSI length and SHA-256. The public source commit must contain the matching installer and verified release workflow.
2. From the owner account, manually dispatch **Approve Windows release** on Main with the exact source commit, version, size and MSI digest. This signs the project's approval of the already tested bytes. It does not claim a GitHub runner built those bytes. The job is owner-only, uses one SHA-pinned GitHub action, and needs only ephemeral read/OIDC/attestation access.
3. Verify the actual public bundle under the exact Fio identity and test the unchanged asset from a staged, isolated update path. Do not publish an installer if the official download does not match those exact bytes. Older releases without attestations remain manual.
4. Upload the same MSI (do not rebuild it), its exact approval bundle as `Fio-<version>-Setup-x64.msi.sigstore.json`, portable ZIP, matching source and checksums. Verify public URLs and digests; run the actual update client against the live release before promoting it. Set Stable latest deliberately. Nightly is still a separate opt-in track.

A build from source needs the existing Rust/MSVC/Windows SDK toolchain and NASM on the build process PATH. The release build assembles the verifier's cryptographic code from locked source; it does not ship NASM, a cloud token, a third-party downloader, or any project signing key.

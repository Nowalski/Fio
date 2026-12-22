//! Verify GitHub Actions' release-approval attestation before allowing a
//! direct install. API digests are discovery hints, not authorization.
use super::{ApiOffer, Channel, MAX_APPROVAL, Offer, Request, bytes, hex, now};
use serde::Deserialize;
use sigstore_verify::{
    VerificationPolicy, VerificationResult,
    trust_root::{SIGSTORE_PRODUCTION_TRUSTED_ROOT, TrustedRoot},
    types::{Bundle, MediaType, Sha256Hash, SignatureContent},
    verify,
};
use url::Url;

const REPO: &str = "Nowalski/Fio";
const REPO_ID: &str = "1498950189";
const OWNER_ID: &str = "21989757";
const REPO_URI: &str = "https://github.com/Nowalski/Fio";
const ISSUER: &str = "https://token.actions.githubusercontent.com";
const REF: &str = "refs/heads/main";
const WORKFLOW: &str =
    "https://github.com/Nowalski/Fio/.github/workflows/approve-windows-release.yml@refs/heads/main";
const PREDICATE: &str = "https://github.com/Nowalski/Fio/attestations/windows-release/v1";
#[derive(Deserialize)]
struct Statement {
    #[serde(rename = "_type")]
    kind: String,
    #[serde(rename = "predicateType")]
    predicate_type: String,
    predicate: Predicate,
    subject: Vec<Subject>,
}
#[derive(Deserialize)]
struct Subject {
    name: String,
    digest: SubjectDigest,
}
#[derive(Deserialize)]
struct SubjectDigest {
    sha256: String,
}
#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Predicate {
    repository: String,
    repository_id: String,
    commit: String,
    tag: String,
    version: String,
    channel: Channel,
    platform: String,
    asset: String,
    bytes: u64,
}
fn verify_identity(bundle: &Bundle, digest: &str, identity: &str) -> Option<VerificationResult> {
    let trust = TrustedRoot::from_json(SIGSTORE_PRODUCTION_TRUSTED_ROOT).ok()?;
    let sha = Sha256Hash::from_hex(digest).ok()?;
    let policy = VerificationPolicy::any_identity()
        .require_identity(identity)
        .require_issuer(ISSUER);
    let result = verify(sha, bundle, &policy, &trust).ok()?;
    (result.certificate_verified() && result.identity_policy_checked() && result.tlog_verified())
        .then_some(result)
}

fn verify_approval(bundle: &Bundle, digest: &str, expected: &Predicate) -> Option<()> {
    if !matches!(bundle.media_type, MediaType::Bundle0_3) {
        return None;
    }
    let proof = verify_identity(bundle, digest, WORKFLOW)?;
    let claims = &proof.certificate()?.ci_claims;
    if claims.source_repository_uri.as_deref() != Some(REPO_URI)
        || claims.source_repository_identifier.as_deref() != Some(REPO_ID)
        || claims.source_repository_owner_identifier.as_deref() != Some(OWNER_ID)
        || claims.source_repository_ref.as_deref() != Some(REF)
        || claims.source_repository_digest.as_deref() != Some(expected.commit.as_str())
        || claims.build_config_digest.as_deref() != Some(expected.commit.as_str())
        || claims.runner_environment.as_deref() != Some("github-hosted")
        || claims.build_trigger.as_deref() != Some("workflow_dispatch")
        || claims.source_repository_visibility_at_signing.as_deref() != Some("public")
    {
        return None;
    }
    let SignatureContent::DsseEnvelope(envelope) = &bundle.content else {
        return None;
    };
    if envelope.payload_type != "application/vnd.in-toto+json" {
        return None;
    }
    let signed: Statement = serde_json::from_slice(envelope.payload.as_bytes()).ok()?;
    (signed.kind == "https://in-toto.io/Statement/v1"
        && signed.predicate_type == PREDICATE
        && &signed.predicate == expected
        && signed.subject.len() == 1
        && signed.subject[0].name == expected.asset
        && signed.subject[0].digest.sha256 == digest)
        .then_some(())
}

const NO_ANSWER: &str = "Couldn't download the release approval. Try again in a moment.";

/// `Err` only when the approval could not be downloaded: that says nothing
/// about the release. A missing or wrong approval is `Ok(None)`.
pub fn check(candidate: &ApiOffer) -> Result<Option<Offer>, &'static str> {
    let mut failed = false;
    let offer = check_with(candidate, |url, kind, limit| {
        bytes(url, kind, limit).inspect_err(|e| {
            failed = e.kind() != std::io::ErrorKind::NotFound;
        })
    });
    if failed { Err(NO_ANSWER) } else { Ok(offer) }
}

fn check_with(
    candidate: &ApiOffer,
    fetch: impl FnOnce(&Url, Request, u64) -> std::io::Result<Vec<u8>>,
) -> Option<Offer> {
    let digest = candidate.digest.as_deref()?.strip_prefix("sha256:")?;
    let hash = hex::<32>(digest)?;
    if !digest
        .bytes()
        .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
        || candidate.commit.len() != 40
        || !candidate
            .commit
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
    {
        return None;
    }
    // The 2026 GitHub attestation index omits inline bundles. Download the
    // release's own bounded companion through the existing asset transport,
    // which only accepts the fixed GitHub API and its single allowlisted CDN.
    let (route, receipt_size) = candidate.approval.as_ref()?;
    if !(1..=MAX_APPROVAL).contains(receipt_size) {
        return None;
    }
    let packet = fetch(route, Request::Asset, MAX_APPROVAL).ok()?;
    if packet.len() as u64 != *receipt_size {
        return None;
    }
    let proof = Bundle::from_json(std::str::from_utf8(&packet).ok()?).ok()?;
    let name = format!("Fio-{}-Setup-x64.msi", candidate.version);
    let expected = Predicate {
        repository: REPO.into(),
        repository_id: REPO_ID.into(),
        commit: candidate.commit.clone(),
        tag: candidate.tag.clone(),
        version: candidate.version.clone(),
        channel: candidate.channel,
        platform: "windows-x64".into(),
        asset: name,
        bytes: candidate.bytes,
    };
    verify_approval(&proof, digest, &expected)?;
    Some(Offer {
        version: candidate.version.clone(),
        channel: candidate.channel,
        switch_track: candidate.switch_track,
        notes: "GitHub release approval verified.".into(),
        page: candidate.page.clone(),
        url: candidate.asset.clone(),
        sha: hash,
        bytes: candidate.bytes,
        expires_unix: now().saturating_add(24 * 3600),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    #[test]
    fn official_github_actions_fixture_rejects_wrong_repo_workflow_ref_and_hash() {
        // Source: Sigstore Rust sigstore-verify v0.18.0, official conda Actions
        // signing fixture. Upstream verifies exact package bytes; here the
        // same reference digest and known issuer/identity exercise Fio's gate.
        let file = include_str!("update-fixtures/conda-attestation.sigstore.json");
        let bundle = Bundle::from_json(file).unwrap();
        let SignatureContent::DsseEnvelope(dsse) = &bundle.content else {
            panic!()
        };
        let fixture: serde_json::Value = serde_json::from_slice(dsse.payload.as_bytes()).unwrap();
        let hash = fixture["subject"][0]["digest"]["sha256"].as_str().unwrap();
        let identity = "https://github.com/prefix-dev/sigstore-example/.github/workflows/action.yaml@refs/heads/main";
        let proof =
            verify_identity(&bundle, hash, identity).expect("the real GitHub Actions fixture");
        assert_eq!(
            proof
                .certificate()
                .unwrap()
                .ci_claims
                .source_repository_uri
                .as_deref(),
            Some("https://github.com/prefix-dev/sigstore-example")
        );
        assert!(
            verify_identity(&bundle, hash, WORKFLOW).is_none(),
            "third-party bundle must never authorize Fio"
        );
        assert!(
            verify_identity(
                &bundle,
                hash,
                &identity.replace("prefix-dev/", "unrelated/")
            )
            .is_none()
        );
        assert!(
            verify_identity(
                &bundle,
                hash,
                &identity.replace("action.yaml", "foreign.yaml")
            )
            .is_none()
        );
        assert!(
            verify_identity(
                &bundle,
                hash,
                &identity.replace("refs/heads/main", "refs/heads/other")
            )
            .is_none()
        );
        assert!(verify_identity(&bundle, &"ab".repeat(32), identity).is_none());
    }

    #[test]
    #[ignore = "run against the actual owner-approved Fio release attestation and the frozen MSI"]
    fn real_owner_approved_fio_release_binds_exact_installer() {
        use std::io::Read;
        let file = PathBuf::from(std::env::var_os("FIO_QA_APPROVED_MSI").expect("frozen MSI"));
        let proof =
            PathBuf::from(std::env::var_os("FIO_QA_FIO_APPROVAL_BUNDLE").expect("approval bundle"));
        let commit = std::env::var("FIO_QA_APPROVED_COMMIT").unwrap();
        let version = env!("FIO_BUILD_VERSION");
        let mut reader = std::fs::File::open(file).unwrap();
        let count = reader.metadata().unwrap().len();
        let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buf = [0u8; 65536];
        loop {
            let n = reader.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            ctx.update(&buf[..n]);
        }
        let digest = ctx
            .finish()
            .as_ref()
            .iter()
            .map(|n| format!("{n:02x}"))
            .collect::<String>();
        let receipt = fs::read(proof).unwrap();
        let bundle = Bundle::from_json(std::str::from_utf8(&receipt).unwrap()).unwrap();
        let expected = Predicate {
            repository: REPO.into(),
            repository_id: REPO_ID.into(),
            commit,
            tag: format!("v{version}"),
            version: version.into(),
            channel: Channel::Stable,
            platform: "windows-x64".into(),
            asset: format!("Fio-{version}-Setup-x64.msi"),
            bytes: count,
        };
        assert!(
            verify_approval(&bundle, &digest, &expected).is_some(),
            "official Fio MSI release approval did not verify"
        );
        let mut candidate = ApiOffer {
            version: expected.version.clone(),
            channel: expected.channel,
            tag: expected.tag.clone(),
            commit: expected.commit.clone(),
            switch_track: false,
            page: Url::parse("https://github.com/Nowalski/Fio/releases").unwrap(),
            asset: Url::parse("https://api.github.com/repos/Nowalski/Fio/releases/assets/42")
                .unwrap(),
            approval: Some((
                Url::parse("https://api.github.com/repos/Nowalski/Fio/releases/assets/43").unwrap(),
                receipt.len() as u64,
            )),
            digest: Some(format!("sha256:{digest}")),
            bytes: count,
        };
        let fetch = |url: &Url, kind: Request, limit: u64| {
            assert_eq!(url.path(), "/repos/Nowalski/Fio/releases/assets/43");
            assert!(matches!(kind, Request::Asset));
            assert_eq!(limit, MAX_APPROVAL);
            Ok(receipt.clone())
        };
        assert!(check_with(&candidate, fetch).is_some());
        candidate.approval.as_mut().unwrap().1 += 1;
        assert!(check_with(&candidate, fetch).is_none());
        candidate.approval = None;
        assert!(
            check_with(&candidate, |_, _, _| panic!(
                "no network for a missing approval"
            ))
            .is_none()
        );
        let mut changed = expected;
        changed.bytes += 1;
        assert!(
            verify_approval(&bundle, &digest, &changed).is_none(),
            "signed installer size must match"
        );
        assert!(
            verify_approval(&bundle, &"ab".repeat(32), &changed).is_none(),
            "altered digest must fail"
        );
    }

    #[test]
    #[ignore = "uses an explicitly supplied public test bundle, not a live updater test"]
    fn external_signed_bundle_fixture() {
        let p = PathBuf::from(std::env::var_os("FIO_QA_SIGSTORE_BUNDLE").expect("fixture input"));
        let b = Bundle::from_json(&fs::read_to_string(p).unwrap()).unwrap();
        let d = std::env::var("FIO_QA_SIGSTORE_DIGEST").unwrap();
        let id = std::env::var("FIO_QA_SIGSTORE_IDENTITY").unwrap();
        assert!(verify_identity(&b, &d, &id).is_some());
    }
}

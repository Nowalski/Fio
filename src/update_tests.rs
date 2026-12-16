use super::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};

const TIME: u64 = 10_000;
fn encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
struct Fixture {
    key: Ed25519KeyPair,
    feed: Feed,
    channel: Channel,
    body: Value,
    installer: Vec<u8>,
}
impl Fixture {
    fn new(channel: Channel, version: &str) -> Self {
        let key = Ed25519KeyPair::from_pkcs8(
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let public = key.public_key().as_ref().try_into().unwrap();
        let feed = Feed::new("Nowalski/Fio", public).unwrap();
        let installer = b"synthetic Fio MSI fixture".to_vec();
        let tag = if channel == Channel::Stable {
            format!("v{version}")
        } else {
            "nightly".into()
        };
        let body = json!({"repository":"Nowalski/Fio","release_tag":tag,
            "version":version,"platform":"windows-x64","channel":channel,
            "installer":format!("Fio-{version}-Setup-x64.msi"),"bytes":installer.len(),
            "sha256":encode(digest::digest(&digest::SHA256,&installer).as_ref()),
            "expires_unix":TIME+3_600,"notes":"One exact frame."});
        Self {
            key,
            feed,
            channel,
            body,
            installer,
        }
    }
    fn signed(&self) -> Vec<u8> {
        let body = self.body.to_string();
        serde_json::to_vec(
            &json!({"body":body,"ed25519":encode(self.key.sign(body.as_bytes()).as_ref())}),
        )
        .unwrap()
    }
    fn github(&self, data: &[u8]) -> Value {
        json!({"tag_name":self.body["release_tag"],"draft":false,
            "prerelease":self.channel==Channel::Nightly,
            "assets":[
                {"id":101,"name":self.channel.manifest(),"size":data.len(),"state":"uploaded"},
                {"id":102,"name":self.body["installer"],"size":self.installer.len(),"state":"uploaded"}]})
    }
    fn find(&self, installed: &str, desired: Channel) -> Result<Option<Offer>, &'static str> {
        let data = self.signed();
        self.with_responses(installed, desired, self.github(&data), data)
    }
    fn with_responses(
        &self,
        installed: &str,
        desired: Channel,
        github: Value,
        data: Vec<u8>,
    ) -> Result<Option<Offer>, &'static str> {
        let mut discovery_calls = 0;
        let result = discover(&self.feed, desired, installed, TIME, |url, kind, limit| {
            discovery_calls += 1;
            match discovery_calls {
                1 => {
                    assert!(matches!(kind, Request::Metadata));
                    assert_eq!(limit, MAX_RELEASE);
                    assert_eq!(
                        url.as_str(),
                        format!(
                            "https://api.github.com/repos/nowalski/fio/releases/{}",
                            desired.route()
                        )
                    );
                    Ok(serde_json::to_vec(&github).unwrap())
                }
                2 => {
                    assert!(matches!(kind, Request::Asset));
                    assert_eq!(limit, MAX_MANIFEST);
                    assert_eq!(
                        url.as_str(),
                        "https://api.github.com/repos/nowalski/fio/releases/assets/101"
                    );
                    Ok(data.clone())
                }
                _ => panic!("discovery must not download the installer or another channel"),
            }
        });
        assert!(discovery_calls <= 2);
        result
    }
}
#[test]
fn stable_and_nightly_discover_only_their_signed_asset() {
    let stable = Fixture::new(Channel::Stable, "0.4.1");
    let n = Fixture::new(Channel::Nightly, "0.4.2-nightly.15");
    let a = stable.find("0.4.0", Channel::Stable).unwrap().unwrap();
    assert_eq!(a.version, "0.4.1");
    assert_eq!(
        a.url.as_str(),
        "https://api.github.com/repos/nowalski/fio/releases/assets/102"
    );
    assert_eq!(a.channel, Channel::Stable);
    assert!(!a.switch_track);
    assert!(n.find("0.4.0", Channel::Stable).is_err());
    assert!(stable.find("0.4.0", Channel::Nightly).is_err());
    let a = n.find("0.4.1", Channel::Nightly).unwrap().unwrap();
    assert!(a.switch_track);
    assert_eq!(a.channel, Channel::Nightly);
    assert_eq!(a.version, "0.4.2-nightly.15");
}
#[test]
fn stable_switch_back_is_separate_while_each_track_blocks_rollbacks() {
    let stable = Fixture::new(Channel::Stable, "0.4.1");
    let n = Fixture::new(Channel::Nightly, "0.4.2-nightly.15");
    assert!(stable.find("0.4.1", Channel::Stable).unwrap().is_none());
    assert!(stable.find("0.4.2", Channel::Stable).unwrap().is_none());
    assert!(
        n.find("0.4.2-nightly.15", Channel::Nightly)
            .unwrap()
            .is_none()
    );
    assert!(
        n.find("0.4.2-nightly.16", Channel::Nightly)
            .unwrap()
            .is_none()
    );
    assert!(
        n.find("0.4.2-nightly.2", Channel::Nightly)
            .unwrap()
            .is_some()
    );
    let restored = stable
        .find("0.4.2-nightly.20", Channel::Stable)
        .unwrap()
        .unwrap();
    assert_eq!(restored.version, "0.4.1");
    assert_eq!(restored.channel, Channel::Stable);
    assert!(restored.switch_track);
}
#[test]
fn tampered_wrong_track_expired_and_wrong_repo_manifests_are_refused() {
    for (field, value) in [
        ("repository", json!("different/other")),
        ("channel", json!("stable")),
        ("platform", json!("linux-x64")),
        ("expires_unix", json!(TIME)),
        ("expires_unix", json!(TIME + 8 * 86_400)),
        ("release_tag", json!("v0.4.1")),
        ("version", json!("0.4.2")),
        ("installer", json!("https://example.invalid/unexpected.exe")),
    ] {
        let mut f = Fixture::new(Channel::Nightly, "0.4.2-nightly.1");
        f.body[field] = value;
        assert!(f.find("0.4.0", Channel::Nightly).is_err(), "{field}");
    }
    let f = Fixture::new(Channel::Stable, "0.4.1");
    let mut envelope: Value = serde_json::from_slice(&f.signed()).unwrap();
    envelope["body"] = json!(
        f.body
            .to_string()
            .replace("One exact frame.", "Other instructions.")
    );
    let corrupt = serde_json::to_vec(&envelope).unwrap();
    assert!(
        f.with_responses("0.4.0", Channel::Stable, f.github(&corrupt), corrupt)
            .is_err()
    );
    let mut wrong = Fixture::new(Channel::Stable, "0.4.1");
    wrong.feed.key[0] ^= 0x80;
    assert!(wrong.find("0.4.0", Channel::Stable).is_err());
}
#[test]
fn missing_duplicate_or_mislabeled_github_assets_never_become_installer_offers() {
    for bad in [
        "draft",
        "tag",
        "manifest state",
        "duplicate",
        "installer size",
        "download size",
        "prerelease",
    ] {
        let f = Fixture::new(Channel::Stable, "0.4.1");
        let signed = f.signed();
        let mut release = f.github(&signed);
        match bad {
            "draft" => release["draft"] = json!(true),
            "tag" => release["tag_name"] = json!("v0.4.2"),
            "manifest state" => release["assets"][0]["state"] = json!("starter"),
            "duplicate" => {
                let a = release["assets"][1].clone();
                release["assets"].as_array_mut().unwrap().push(a);
            }
            "installer size" => release["assets"][1]["size"] = json!(3),
            "download size" => release["assets"][0]["size"] = json!(signed.len() + 1),
            "prerelease" => release["prerelease"] = json!(true),
            _ => unreachable!(),
        }
        assert!(
            f.with_responses("0.4.0", Channel::Stable, release, signed)
                .is_err(),
            "{bad}"
        );
    }
}
#[test]
fn asset_edge_is_exact_and_cannot_change_to_another_origin() {
    let u = asset_redirect("https://release-assets.githubusercontent.com/a?sig=ephemeral").unwrap();
    assert_eq!(u.query(), Some("sig=ephemeral"));
    for url in [
        "http://release-assets.githubusercontent.com/a?sig=1",
        "https://release-assets.githubusercontent.com:444/a?sig=1",
        "https://release-assets.githubusercontent.com:443/a?sig=1",
        "https://release-assets.githubusercontent.com.evil.invalid/a?sig=1",
        "https://guest@release-assets.githubusercontent.com/a?sig=1",
        "https://release-assets.githubusercontent.com/a?sig=1#fragment",
        "https://release-assets.githubusercontent.com/a",
        "https://127.0.0.1/a?sig=1",
        "//release-assets.githubusercontent.com/a?sig=1",
    ] {
        assert!(asset_redirect(url).is_none(), "{url}");
    }
    for repo in [
        "../Fio",
        "Nowalski/Fio?other",
        "evil://Nowalski/Fio",
        "Nowalski/Fio/x",
        "Nowalski/%2f",
    ] {
        assert!(Feed::new(repo, [1; 32]).is_none());
    }
}
#[test]
fn byte_count_and_digest_both_guard_installer() {
    let f = Fixture::new(Channel::Stable, "0.4.1");
    let offer = f.find("0.4.0", Channel::Stable).unwrap().unwrap();
    let hash = digest::digest(&digest::SHA256, &f.installer);
    assert!(payload_matches(&offer, f.installer.len() as u64, &hash));
    assert!(!payload_matches(
        &offer,
        (f.installer.len() + 1) as u64,
        &hash
    ));
    let corrupt = digest::digest(&digest::SHA256, b"random synthetic data");
    assert!(!payload_matches(&offer, f.installer.len() as u64, &corrupt));
}
#[test]
fn stable_is_a_backward_compatible_default_and_unknown_track_preserves_prefs() {
    let old: crate::core::Settings =
        serde_json::from_str(r#"{"volume":32.0,"resume":false}"#).unwrap();
    assert_eq!(old.update_channel, Channel::Stable);
    let future: crate::core::Settings =
        serde_json::from_str(r#"{"volume":21.0,"update_channel":"experimental"}"#).unwrap();
    assert_eq!(future.volume, 21.);
    assert_eq!(future.update_channel, Channel::Stable);
    let night: crate::core::Settings =
        serde_json::from_str(r#"{"update_channel":"nightly"}"#).unwrap();
    assert_eq!(night.update_channel, Channel::Nightly);
}

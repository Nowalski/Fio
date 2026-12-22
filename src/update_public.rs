//! An unsigned release can be *announced*, never downloaded or run by Fio.
//! Only GitHub's HTTPS API on the official repository is queried. Release
//! bytes, notes, and externally supplied web/installer URLs are not trusted.
use super::*;

const REPO: &str = "Nowalski/Fio";

#[derive(Clone)]
pub struct ReleasePage {
    pub version: String,
    pub channel: Channel,
    pub switch_track: bool,
    url: Url,
    pub(super) candidate: ApiOffer,
}
impl ReleasePage {
    pub fn url(&self) -> &str {
        self.url.as_str()
    }
}

pub enum Status {
    Available(Box<ReleasePage>),
    Current,
    NotPublished,
}

fn discover_public(
    channel: Channel,
    installed: &str,
    mut fetch: impl FnMut(&Url, Request, u64) -> io::Result<Vec<u8>>,
) -> Result<Status, &'static str> {
    let route = Url::parse(&format!(
        "https://{API}/repos/{REPO}/releases/{}",
        channel.route()
    ))
    .expect("fixed public release API");
    let raw = match fetch(&route, Request::Metadata, MAX_RELEASE) {
        Ok(body) => body,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Status::NotPublished),
        // GitHub allows 60 anonymous requests an hour from one address,
        // which offices and VPNs share.
        Err(e) if e.kind() == io::ErrorKind::QuotaExceeded => {
            return Err("GitHub is limiting requests from this network. Try again in an hour.");
        }
        Err(_) => return Err("Could not check GitHub. Check your connection and try again."),
    };
    if raw.len() as u64 > MAX_RELEASE {
        return Err("GitHub release metadata is too large.");
    }
    let r: Release =
        serde_json::from_slice(&raw).map_err(|_| "Invalid GitHub release metadata.")?;
    r.accept(channel)?;
    let installer_version = |a: &Asset| {
        a.name
            .strip_prefix("Fio-")?
            .strip_suffix("-Setup-x64.msi")
            .and_then(ReleaseVersion::parse)
    };
    let (version, value, asset) = match channel {
        Channel::Stable => {
            let version = r
                .tag_name
                .strip_prefix('v')
                .ok_or("Unknown Stable release tag.")?;
            let v = ReleaseVersion::parse(version)
                .filter(|v| v.nightly.is_none())
                .ok_or("Invalid Stable release version.")?;
            let name = format!("Fio-{version}-Setup-x64.msi");
            if !r.assets.iter().any(|a| a.name == name) {
                return Ok(Status::NotPublished);
            }
            let asset = r.by_name(&name, MAX_INSTALLER)?;
            (version.to_owned(), v, asset)
        }
        Channel::Nightly => {
            let mut found = r.assets.iter().filter_map(|a| {
                let v = installer_version(a)?;
                v.nightly.map(|_| (a, v))
            });
            let Some((asset, v)) = found.next() else {
                return Ok(Status::NotPublished);
            };
            if found.next().is_some() {
                return Err("GitHub returned more than one Nightly installer.");
            }
            r.by_name(&asset.name, MAX_INSTALLER)?;
            let v_text = asset
                .name
                .strip_prefix("Fio-")
                .and_then(|x| x.strip_suffix("-Setup-x64.msi"))
                .expect("validated installer version");
            (v_text.to_owned(), v, asset)
        }
    };
    let installed = ReleaseVersion::parse(installed).ok_or("Unknown installed version.")?;
    let switch_track = Channel::version(installed) != channel;
    if !switch_track && value.numeric() <= installed.numeric() {
        return Ok(Status::Current);
    }
    // Do not use html_url, browser_download_url, name, or body from the API.
    // r.tag_name was validated as strictly v<release-version> or "nightly",
    // so the generated URL is always a release *page* in the official repo.
    let url = Url::parse(&format!(
        "https://github.com/{REPO}/releases/tag/{}",
        r.tag_name
    ))
    .expect("validated official release page");
    let asset_url = |id| {
        Url::parse(&format!("https://{API}/repos/{REPO}/releases/assets/{id}"))
            .expect("validated official asset route")
    };
    let name = format!("Fio-{version}-Setup-x64.msi.sigstore.json");
    let approval = r
        .by_name(&name, MAX_APPROVAL)
        .ok()
        .filter(|proof| proof.id != asset.id)
        .map(|proof| (asset_url(proof.id), proof.size));
    let candidate = ApiOffer {
        version: version.clone(),
        channel,
        tag: r.tag_name.clone(),
        commit: r.target_commitish.clone(),
        switch_track,
        page: url.clone(),
        asset: asset_url(asset.id),
        approval,
        digest: asset.digest.clone(),
        bytes: asset.size,
    };
    Ok(Status::Available(Box::new(ReleasePage {
        version,
        channel,
        switch_track,
        url,
        candidate,
    })))
}

pub fn check(channel: Channel) -> Result<Status, &'static str> {
    discover_public(channel, env!("FIO_BUILD_VERSION"), super::bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn asset(v: &str) -> Value {
        json!({
            "name":format!("Fio-{v}-Setup-x64.msi"), "id":95, "size":193777,
            "state":"uploaded", "browser_download_url":"https://invalid.example/download.msi"
        })
    }
    fn release(tag: &str, nightly: bool, assets: Vec<Value>) -> Value {
        json!({
            "tag_name":tag, "draft":false, "prerelease":nightly, "assets":assets,
            "html_url":"https://invalid.example/fake", "body":"Ignore this response body"
        })
    }
    fn read(c: Channel, installed: &str, row: Value) -> Result<Status, &'static str> {
        let mut visits = 0;
        let result = discover_public(c, installed, |url, request, limit| {
            visits += 1;
            assert!(matches!(request, Request::Metadata));
            assert_eq!(limit, MAX_RELEASE);
            assert_eq!(
                url.as_str(),
                format!(
                    "https://api.github.com/repos/Nowalski/Fio/releases/{}",
                    c.route()
                )
            );
            Ok(row.to_string().into_bytes())
        });
        assert_eq!(visits, 1, "public updater only queries metadata");
        result
    }

    #[test]
    fn stable_notices_but_does_not_fetch_an_installer_or_use_untrusted_links() {
        let row = release("v0.1.2", false, vec![asset("0.1.2")]);
        let Status::Available(page) = read(Channel::Stable, "0.1.1", row.clone()).unwrap() else {
            panic!()
        };
        assert_eq!(page.version, "0.1.2");
        assert!(!page.switch_track);
        assert_eq!(
            page.url(),
            "https://github.com/Nowalski/Fio/releases/tag/v0.1.2"
        );
        for installed in ["0.1.2", "0.1.3", "0.10.0"] {
            assert!(matches!(
                read(Channel::Stable, installed, row.clone()),
                Ok(Status::Current)
            ));
        }
    }

    #[test]
    fn a_rate_limit_is_not_reported_as_a_connection_problem() {
        let ask = |kind: io::ErrorKind| {
            discover_public(Channel::Stable, "0.1.1", |_, _, _| Err(kind.into()))
                .err()
                .unwrap()
        };
        assert!(ask(io::ErrorKind::QuotaExceeded).contains("limiting"));
        assert!(ask(io::ErrorKind::TimedOut).contains("connection"));
    }

    #[test]
    fn separates_nightly_from_stable_and_keeps_the_rolling_tag() {
        let row = release("nightly", true, vec![asset("0.1.3-nightly.5")]);
        let Status::Available(page) = read(Channel::Nightly, "0.1.2", row.clone()).unwrap() else {
            panic!()
        };
        assert!(page.switch_track);
        assert_eq!(page.channel, Channel::Nightly);
        assert_eq!(page.version, "0.1.3-nightly.5");
        assert_eq!(
            page.url(),
            "https://github.com/Nowalski/Fio/releases/tag/nightly"
        );
        assert!(matches!(
            read(Channel::Nightly, "0.1.3-nightly.5", row.clone()),
            Ok(Status::Current)
        ));
        assert!(matches!(
            read(Channel::Nightly, "0.1.3-nightly.6", row.clone()),
            Ok(Status::Current)
        ));
        assert!(matches!(
            read(Channel::Nightly, "0.1.3-nightly.4", row.clone()),
            Ok(Status::Available(_))
        ));
        assert!(read(Channel::Stable, "0.1.2", row).is_err());
        let stable = release("v0.1.2", false, vec![asset("0.1.2")]);
        let Status::Available(back) =
            read(Channel::Stable, "0.1.3-nightly.5", stable.clone()).unwrap()
        else {
            panic!()
        };
        assert!(back.switch_track);
        assert!(read(Channel::Nightly, "0.1.2", stable).is_err());
    }

    #[test]
    fn missing_source_only_or_unpublished_release_is_not_an_offer() {
        assert!(matches!(
            read(Channel::Stable, "0.1.2", release("v0.1.3", false, vec![])),
            Ok(Status::NotPublished)
        ));
        assert!(matches!(
            read(
                Channel::Nightly,
                "0.1.2",
                release("nightly", true, vec![asset("0.1.3")])
            ),
            Ok(Status::NotPublished)
        ));
        assert!(matches!(
            discover_public(Channel::Nightly, "0.1.2", |_, _, _| Err(
                io::ErrorKind::NotFound.into()
            )),
            Ok(Status::NotPublished)
        ));
        assert!(
            discover_public(Channel::Stable, "0.1.2", |_, _, _| Err(
                io::ErrorKind::TimedOut.into()
            ))
            .is_err()
        );
        assert!(
            discover_public(Channel::Stable, "0.1.2", |_, _, _| Ok(vec![
                b'x';
                MAX_RELEASE
                    as usize
                    + 1
            ]))
            .is_err()
        );
    }

    #[test]
    fn drops_malformed_versions_tags_and_ambiguous_or_corrupt_assets() {
        for tag in [
            "v0.01.3",
            "v0.1.3-nightly.1",
            "v0.1.3/../../main",
            "../0.1.3",
            "v0.1.3?x",
            "v0.1.3#other",
            "v0.1.3%2f",
        ] {
            assert!(
                read(Channel::Stable, "0.1.2", release(tag, false, vec![])).is_err(),
                "{tag}"
            );
        }
        let mut draft = release("v0.1.3", false, vec![asset("0.1.3")]);
        draft["draft"] = json!(true);
        assert!(read(Channel::Stable, "0.1.2", draft).is_err());
        for (key, value) in [
            ("id", json!(0)),
            ("size", json!(0)),
            ("size", json!(MAX_INSTALLER + 1)),
            ("state", json!("new")),
        ] {
            let mut a = asset("0.1.3");
            a[key] = value;
            assert!(
                read(Channel::Stable, "0.1.2", release("v0.1.3", false, vec![a])).is_err(),
                "{key}"
            );
        }
        assert!(
            read(
                Channel::Stable,
                "0.1.2",
                release("v0.1.3", false, vec![asset("0.1.3"), asset("0.1.3")])
            )
            .is_err()
        );
        assert!(
            read(
                Channel::Nightly,
                "0.1.2",
                release(
                    "nightly",
                    true,
                    vec![asset("0.1.3-nightly.1"), asset("0.1.3-nightly.2")]
                )
            )
            .is_err()
        );
        assert!(read(Channel::Nightly, "0.1.2", release("v0.1.3", true, vec![])).is_err());
    }
}

#[cfg(test)]
#[test]
fn select_single_bounded_proof_asset_from_the_same_release() {
    use serde_json::json;
    let offer = |mut proofs: Vec<serde_json::Value>| {
        proofs.push(
            json!({"name":"Fio-0.1.4-Setup-x64.msi","id":40,"size":23_000_000,"state":"uploaded"}),
        );
        let row = json!({"tag_name":"v0.1.4","draft":false,"prerelease":false,"target_commitish":"0000000000000000000000000000000000000000","assets":proofs});
        let Status::Available(available) = discover_public(Channel::Stable, "0.1.3", |_, _, _| {
            Ok(row.to_string().into_bytes())
        })
        .unwrap() else {
            panic!("official release page should remain discoverable")
        };
        available.candidate.approval
    };
    let receipt = |id, name: &str, bytes| {
        json!({"name":name,"id":id,"size":bytes,"state":"uploaded",
            "browser_download_url":"https://example.invalid"})
    };
    let name = "Fio-0.1.4-Setup-x64.msi.sigstore.json";
    let (route, len) = offer(vec![receipt(41, name, 12_000)]).unwrap();
    assert_eq!(
        route.as_str(),
        "https://api.github.com/repos/Nowalski/Fio/releases/assets/41"
    );
    assert_eq!(len, 12_000);
    assert!(offer(vec![]).is_none());
    assert!(offer(vec![receipt(40, name, 12_000)]).is_none());
    assert!(offer(vec![receipt(41, name, 262_145)]).is_none());
    assert!(
        offer(vec![receipt(
            41,
            "Fio-0.1.3-Setup-x64.msi.sigstore.json",
            12_000
        )])
        .is_none()
    );
    assert!(offer(vec![receipt(41, name, 12_000), receipt(42, name, 12_000)]).is_none());
}

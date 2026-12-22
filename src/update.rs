//! Check GitHub Releases only on request. Authenticate signed downloads;
//! verify GitHub Actions approvals via Sigstore if no separate feed key is configured.
#[path = "update_attestation.rs"]
mod attestation;
#[path = "update_install.rs"]
pub mod install;
#[path = "update_public.rs"]
pub mod public;
use crate::release_version::ReleaseVersion;
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use std::{
    ffi::c_void,
    io,
    ptr::{null, null_mut},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

const API: &str = "api.github.com";
const ASSET_EDGE: &str = "release-assets.githubusercontent.com";
const MAX_RELEASE: u64 = 512 * 1024;
const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_APPROVAL: u64 = 256 * 1024;
const MAX_INSTALLER: u64 = 192 * 1024 * 1024;
const NO_CHANNEL: &str = "No signed GitHub Releases feed is configured in this build.";

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Nightly,
}
impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Nightly => "Nightly",
        }
    }
    fn route(self) -> &'static str {
        match self {
            Self::Stable => "latest",
            Self::Nightly => "tags/nightly",
        }
    }
    fn manifest(self) -> &'static str {
        match self {
            Self::Stable => "fio-stable-windows-x64.json",
            Self::Nightly => "fio-nightly-windows-x64.json",
        }
    }
    fn maximum_validity(self) -> u64 {
        match self {
            Self::Stable => 180 * 86_400,
            Self::Nightly => 7 * 86_400,
        }
    }
    fn version(v: ReleaseVersion) -> Self {
        if v.nightly.is_some() {
            Self::Nightly
        } else {
            Self::Stable
        }
    }
    pub fn installed() -> Self {
        Self::version(ReleaseVersion::parse(env!("FIO_BUILD_VERSION")).expect("build version"))
    }
}
pub fn deserialize_channel<'de, D>(de: D) -> Result<Channel, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(de)?.as_str() {
        Some("nightly") => Channel::Nightly,
        _ => Channel::Stable,
    })
}

#[derive(Clone)]
pub struct Offer {
    pub version: String,
    pub channel: Channel,
    pub notes: String,
    pub switch_track: bool,
    pub page: Url,
    url: Url,
    sha: [u8; 32],
    bytes: u64,
    expires_unix: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    body: String,
    ed25519: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    repository: String,
    release_tag: String,
    version: String,
    platform: String,
    channel: Channel,
    installer: String,
    sha256: String,
    bytes: u64,
    expires_unix: u64,
    notes: String,
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
    #[serde(default)]
    target_commitish: String,
}
#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    size: u64,
    state: String,
    #[serde(default)]
    digest: Option<String>,
}
#[derive(Clone)]
struct ApiOffer {
    version: String,
    tag: String,
    commit: String,
    channel: Channel,
    switch_track: bool,
    page: Url,
    asset: Url,
    approval: Option<(Url, u64)>,
    digest: Option<String>,
    bytes: u64,
}

struct Feed {
    repo: String,
    key: [u8; 32],
}
impl Feed {
    fn new(repo: &str, key: [u8; 32]) -> Option<Self> {
        let (owner, name) = repo.split_once('/')?;
        let safe = |part: &str| {
            !part.is_empty()
                && part.len() <= 100
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'.' | b'_' | b'-'))
        };
        (safe(owner) && safe(name) && key != [0; 32]).then(|| Self {
            repo: repo.to_ascii_lowercase(),
            key,
        })
    }
    fn metadata(&self, channel: Channel) -> Url {
        self.api(&format!("releases/{}", channel.route()))
    }
    fn asset(&self, id: u64) -> Url {
        self.api(&format!("releases/assets/{id}"))
    }
    fn api(&self, suffix: &str) -> Url {
        Url::parse(&format!("https://{API}/repos/{}/{suffix}", self.repo))
            .expect("validated feed route")
    }
}
fn hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 || !s.bytes().all(|x| x.is_ascii_hexdigit()) {
        return None;
    }
    let mut dest = [0; N];
    for (i, byte) in dest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(dest)
}
pub fn configured() -> bool {
    config().is_ok()
}
fn config() -> Result<Feed, &'static str> {
    let repo = option_env!("FIO_GITHUB_RELEASE_REPO").ok_or(NO_CHANNEL)?;
    let key = option_env!("FIO_UPDATE_PUBLIC_KEY_HEX")
        .and_then(hex::<32>)
        .ok_or(NO_CHANNEL)?;
    Feed::new(repo, key).ok_or(NO_CHANNEL)
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn signed_manifest(
    raw: &[u8],
    feed: &Feed,
    channel: Channel,
    now: u64,
) -> Result<Manifest, &'static str> {
    if raw.len() as u64 > MAX_MANIFEST {
        return Err("The update manifest is too large.");
    }
    let envelope: Envelope = serde_json::from_slice(raw).map_err(|_| "Invalid update manifest.")?;
    let sig = hex::<64>(&envelope.ed25519).ok_or("Invalid update signature.")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, feed.key)
        .verify(envelope.body.as_bytes(), &sig)
        .map_err(|_| "Update signature did not verify.")?;
    let m: Manifest =
        serde_json::from_str(&envelope.body).map_err(|_| "Invalid signed update data.")?;
    if m.platform != "windows-x64"
        || m.channel != channel
        || !m.repository.eq_ignore_ascii_case(&feed.repo)
        || m.expires_unix <= now
        || m.expires_unix.saturating_sub(now) > channel.maximum_validity()
    {
        return Err("The signed release is expired or not for this channel, repository or system.");
    }
    Ok(m)
}
impl Release {
    fn accept(&self, channel: Channel) -> Result<(), &'static str> {
        if self.draft
            || self.prerelease != (channel == Channel::Nightly)
            || self.assets.len() > 100
            || (channel == Channel::Nightly && self.tag_name != "nightly")
        {
            return Err("GitHub did not return a release for the selected channel.");
        }
        Ok(())
    }
    fn by_name(&self, name: &str, limit: u64) -> Result<&Asset, &'static str> {
        let mut found = self.assets.iter().filter(|a| a.name == name);
        let Some(first) = found.next() else {
            return Err("The selected release is missing its signed manifest or installer.");
        };
        if found.next().is_some()
            || first.id == 0
            || first.state != "uploaded"
            || !(1..=limit).contains(&first.size)
        {
            return Err("GitHub returned ambiguous or incomplete release assets.");
        }
        Ok(first)
    }
}
fn select(
    feed: &Feed,
    release: &Release,
    m: Manifest,
    installed: &str,
) -> Result<Option<Offer>, &'static str> {
    let current = ReleaseVersion::parse(installed).ok_or("Unknown installed version.")?;
    let v = ReleaseVersion::parse(&m.version).ok_or("Invalid signed update version.")?;
    let channel = m.channel;
    let tag = if channel == Channel::Stable {
        format!("v{}", m.version)
    } else {
        "nightly".to_owned()
    };
    let filename = format!("Fio-{}-Setup-x64.msi", m.version);
    if Channel::version(v) != channel
        || m.release_tag != tag
        || release.tag_name != tag
        || m.installer != filename
    {
        return Err("Signed version, channel, tag, or installer filename did not match.");
    }
    let a = release.by_name(&filename, MAX_INSTALLER)?;
    let sha = hex::<32>(&m.sha256).ok_or("Invalid installer digest.")?;
    if a.size != m.bytes
        || m.notes.chars().count() > 320
        || m.notes.chars().any(|x| x.is_control() && x != '\n')
    {
        return Err("The installer size or signed release summary did not match.");
    }
    let switch = Channel::version(current) != channel;
    if !switch && v.numeric() <= current.numeric() {
        return Ok(None);
    }
    Ok(Some(Offer {
        version: m.version,
        channel,
        notes: m.notes,
        switch_track: switch,
        page: Url::parse(&format!(
            "https://github.com/{}/releases/tag/{tag}",
            feed.repo
        ))
        .expect("validated signed release page"),
        url: feed.asset(a.id),
        sha,
        bytes: m.bytes,
        expires_unix: m.expires_unix,
    }))
}
#[derive(Clone, Copy)]
enum Request {
    Metadata,
    Asset,
}
impl Request {
    fn header(self) -> windows_sys::core::PCWSTR {
        match self {
            Self::Metadata => {
                w!("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2026-03-10\r\n")
            }
            Self::Asset => {
                w!("Accept: application/octet-stream\r\nX-GitHub-Api-Version: 2026-03-10\r\n")
            }
        }
    }
}
fn asset_redirect(location: &str) -> Option<Url> {
    if location.len() > 12_000
        || !location.starts_with("https://")
        || location
            .chars()
            .any(|x| x.is_control() || x.is_whitespace() || x == '\\')
    {
        return None;
    }
    let raw_host = location.strip_prefix("https://")?.split('/').next()?;
    if !raw_host.eq_ignore_ascii_case(ASSET_EDGE) {
        return None;
    }
    let u = Url::parse(location).ok()?;
    (u.host_str() == Some(ASSET_EDGE)
        && u.port().is_none()
        && u.fragment().is_none()
        && !u.path().is_empty()
        && u.path() != "/"
        && u.query().is_some())
    .then_some(u)
}
struct Internet(*mut c_void);
impl Internet {
    fn new(ptr: *mut c_void) -> io::Result<Self> {
        if ptr.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(ptr))
        }
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn present(ok: i32) -> io::Result<()> {
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
enum Transfer {
    Body(u64),
    Edge(Url),
    Missing,
}
fn request(
    url: &Url,
    headers: windows_sys::core::PCWSTR,
    edge: bool,
    limit: u64,
    deadline: Instant,
    store: &mut impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Transfer> {
    // No automatic redirects, OS authentication, cookies or insecure TLS.
    // An asset endpoint alone may hand off to one exact GitHub CDN hostname.
    // The system proxy is used (networks that require one could never
    // check); signatures and attestations are verified either way.
    unsafe {
        let session = Internet::new(WinHttpOpen(
            w!("FioUpdate/2"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        let protocols = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        present(WinHttpSetOption(
            session.0,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            (&raw const protocols).cast(),
            std::mem::size_of_val(&protocols) as u32,
        ))?;
        present(WinHttpSetTimeouts(session.0, 4_000, 4_000, 5_000, 5_000))?;
        let host = utf16(
            url.host_str()
                .ok_or_else(|| io::Error::other("Missing host"))?,
        );
        let conn = Internet::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let object = url
            .query()
            .map_or_else(|| url.path().to_owned(), |q| format!("{}?{q}", url.path()));
        let path = utf16(&object);
        let req = Internet::new(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let mask =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        present(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const mask).cast(),
            4,
        ))?;
        present(WinHttpSendRequest(
            req.0,
            headers,
            if headers.is_null() { 0 } else { u32::MAX },
            null(),
            0,
            0,
            0,
        ))?;
        present(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0_u32;
        let mut size = 4;
        present(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        ))?;
        if status == 302 && edge {
            let mut location = vec![0u16; 12_001];
            let mut bytes = (location.len() * 2) as u32;
            present(WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_LOCATION,
                null(),
                location.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            ))?;
            let len = location
                .iter()
                .position(|n| *n == 0)
                .unwrap_or(location.len());
            let text = String::from_utf16(&location[..len])
                .map_err(|_| io::Error::other("Invalid GitHub asset redirect."))?;
            return asset_redirect(&text)
                .map(Transfer::Edge)
                .ok_or_else(|| io::Error::other("Unapproved GitHub asset redirect."));
        }
        if status == 404 {
            return Ok(Transfer::Missing);
        }
        if matches!(status, 403 | 429) {
            return Err(io::ErrorKind::QuotaExceeded.into());
        }
        if status != 200 {
            return Err(io::Error::other(
                "The published release could not be fetched.",
            ));
        }
        let mut chunk = [0; 32 * 1024];
        let mut total = 0;
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::other("Release transfer timed out."));
            }
            let mut n = 0;
            present(WinHttpReadData(
                req.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut n,
            ))?;
            if n == 0 {
                return Ok(Transfer::Body(total));
            }
            total += u64::from(n);
            if total > limit {
                return Err(io::Error::other("Release exceeds its allowed size."));
            }
            store(&chunk[..n as usize])?;
        }
    }
}
fn get(
    url: &Url,
    kind: Request,
    limit: u64,
    mut store: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<u64> {
    if url.host_str() != Some(API) || url.scheme() != "https" {
        return Err(io::Error::other("Unexpected release origin."));
    }
    // 90 s, or long enough for the whole limit at about 1 Mbit/s: an
    // installer is tens of MB. A stall still ends on the per-read timeout.
    let allowed = Duration::from_secs(90).max(Duration::from_secs(limit / (128 * 1024)));
    let deadline = Instant::now() + allowed;
    match request(
        url,
        kind.header(),
        matches!(kind, Request::Asset),
        limit,
        deadline,
        &mut store,
    )? {
        Transfer::Body(n) => Ok(n),
        Transfer::Missing => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Release not found.",
        )),
        Transfer::Edge(other) => match request(&other, null(), false, limit, deadline, &mut store)?
        {
            Transfer::Body(n) => Ok(n),
            Transfer::Missing => Err(io::Error::new(io::ErrorKind::NotFound, "Asset not found.")),
            Transfer::Edge(_) => Err(io::Error::other("Nested asset redirect refused.")),
        },
    }
}
fn bytes(url: &Url, kind: Request, limit: u64) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    get(url, kind, limit, |data| {
        body.extend_from_slice(data);
        Ok(())
    })?;
    Ok(body)
}
fn discover(
    feed: &Feed,
    channel: Channel,
    installed: &str,
    time: u64,
    mut fetch: impl FnMut(&Url, Request, u64) -> io::Result<Vec<u8>>,
) -> Result<Option<Offer>, &'static str> {
    let meta = fetch(&feed.metadata(channel), Request::Metadata, MAX_RELEASE)
        .map_err(|_| "Could not read a public GitHub release for this channel.")?;
    if meta.len() as u64 > MAX_RELEASE {
        return Err("GitHub release metadata is too large.");
    }
    let release: Release =
        serde_json::from_slice(&meta).map_err(|_| "Invalid GitHub release metadata.")?;
    release.accept(channel)?;
    let manifest = release.by_name(channel.manifest(), MAX_MANIFEST)?;
    let data = fetch(&feed.asset(manifest.id), Request::Asset, MAX_MANIFEST)
        .map_err(|_| "Could not fetch the signed GitHub manifest.")?;
    if data.len() as u64 != manifest.size {
        return Err("Signed manifest download size did not match.");
    }
    let m = signed_manifest(&data, feed, channel, time)?;
    select(feed, &release, m, installed)
}
pub enum Check {
    Signed(Option<Box<Offer>>),
    Public(public::Status),
}
pub fn check(channel: Channel) -> Result<Check, &'static str> {
    if configured() {
        discover(&config()?, channel, env!("FIO_BUILD_VERSION"), now(), bytes)
            .map(|offer| Check::Signed(offer.map(Box::new)))
    } else {
        let outcome = public::check(channel)?;
        if let public::Status::Available(page) = &outcome
            && let Some(offer) = attestation::check(&page.candidate)?
        {
            return Ok(Check::Signed(Some(Box::new(offer))));
        }
        Ok(Check::Public(outcome))
    }
}
fn payload_matches(offer: &Offer, bytes: u64, digest: &digest::Digest) -> bool {
    bytes == offer.bytes && digest.as_ref() == offer.sha
}
#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;

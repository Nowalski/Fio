//! Check for updates on Linux. Only when asked: Fio asks GitHub for the
//! latest stable release through the system's libcurl (loaded at that
//! moment, never linked) and, when it is newer, offers its Debian package.
//! Fio never installs it: a `.deb` goes through apt, which the person runs.
use super::{Desktop, ffi::*};
use crate::release_version::ReleaseVersion;
use libloading::os::unix::Library;
use std::{
    ffi::{CString, c_char, c_int, c_long, c_void},
    ptr::null_mut,
    sync::mpsc,
};

const LATEST: &str = "https://api.github.com/repos/Nowalski/Fio/releases/latest";
const RELEASES: &str = "https://github.com/Nowalski/Fio/releases/latest";
/// The answer is a few kilobytes; refuse anything far larger.
const LIMIT: usize = 512 * 1024;

#[derive(Debug, PartialEq)]
pub(super) enum Found {
    Current(String),
    Newer {
        version: String,
        deb: Option<String>,
    },
}

#[derive(Default)]
pub(super) struct Updates {
    pending: Option<mpsc::Receiver<Result<Found, String>>>,
    offer: Option<String>,
}

/// Read GitHub's latest-release answer for this build's version.
pub(super) fn judge(body: &[u8], running: &str) -> Result<Found, String> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "GitHub sent an unreadable answer.")?;
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return Err("GitHub did not report a stable release.".into());
    }
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let latest = tag
        .strip_prefix('v')
        .and_then(ReleaseVersion::parse)
        .filter(|r| r.nightly.is_none())
        .ok_or("GitHub reported an unexpected version.")?;
    let mine = ReleaseVersion::parse(running).ok_or("This build has no release version.")?;
    let version = tag.trim_start_matches('v').to_owned();
    // A nightly is newer than the last stable, but older than its own.
    if latest.base < mine.base || (latest.base == mine.base && mine.nightly.is_none()) {
        return Ok(Found::Current(version));
    }
    let want = format!("fio-player_{version}_amd64.deb");
    // Only amd64 packages are published; other builds get the release page.
    let deb = v["assets"]
        .as_array()
        .filter(|_| cfg!(target_arch = "x86_64"))
        .and_then(|a| {
            a.iter()
                .find(|x| x["name"].as_str() == Some(want.as_str()))
                .and_then(|x| x["browser_download_url"].as_str())
                .filter(|u| u.starts_with("https://github.com/Nowalski/Fio/releases/download/"))
                .map(str::to_owned)
        });
    Ok(Found::Newer { version, deb })
}

type Easy = *mut c_void;
unsafe extern "C" fn collect(
    data: *const c_char,
    size: usize,
    n: usize,
    out: *mut c_void,
) -> usize {
    let len = size.saturating_mul(n);
    let buf = unsafe { &mut *out.cast::<Vec<u8>>() };
    if buf.len() + len > LIMIT {
        return 0;
    }
    buf.extend_from_slice(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len) });
    len
}

/// One HTTPS GET through libcurl, HTTPS only, with a short timeout.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    const URL: c_int = 10002;
    const USERAGENT: c_int = 10018;
    const WRITEDATA: c_int = 10001;
    const WRITEFUNCTION: c_int = 20011;
    const FOLLOWLOCATION: c_int = 52;
    const FAILONERROR: c_int = 45;
    const TIMEOUT: c_int = 13;
    const PROTOCOLS: c_int = 181;
    const REDIR_PROTOCOLS: c_int = 182;
    const HTTPS: c_long = 2;
    const HTTP_ERROR: c_int = 22;
    const RESPONSE_CODE: c_int = 0x20_0002;
    let unavailable = |_| {
        if cfg!(target_os = "macos") {
            "Couldn't load the system's libcurl to check for updates.".to_string()
        } else {
            "Checking needs the system's libcurl (package libcurl4t64, or libcurl4 on older systems)."
                .to_string()
        }
    };
    unsafe {
        #[cfg(target_os = "macos")]
        let lib = Library::new("/usr/lib/libcurl.4.dylib").map_err(unavailable)?;
        #[cfg(not(target_os = "macos"))]
        let lib = Library::new("libcurl.so.4").map_err(unavailable)?;
        let init = *lib
            .get::<unsafe extern "C" fn() -> Easy>(b"curl_easy_init")
            .map_err(unavailable)?;
        let setopt = *lib
            .get::<unsafe extern "C" fn(Easy, c_int, ...) -> c_int>(b"curl_easy_setopt")
            .map_err(unavailable)?;
        let perform = *lib
            .get::<unsafe extern "C" fn(Easy) -> c_int>(b"curl_easy_perform")
            .map_err(unavailable)?;
        let getinfo = *lib
            .get::<unsafe extern "C" fn(Easy, c_int, ...) -> c_int>(b"curl_easy_getinfo")
            .map_err(unavailable)?;
        let cleanup = *lib
            .get::<unsafe extern "C" fn(Easy)>(b"curl_easy_cleanup")
            .map_err(unavailable)?;
        let easy = init();
        if easy.is_null() {
            return Err("Could not start the update check.".into());
        }
        let url = CString::new(url).map_err(|e| e.to_string())?;
        let agent = CString::new(format!("FioPlayer/{}", env!("CARGO_PKG_VERSION"))).unwrap();
        let mut body: Vec<u8> = Vec::new();
        let ok = setopt(easy, URL, url.as_ptr()) == 0
            && setopt(easy, USERAGENT, agent.as_ptr()) == 0
            && setopt(easy, PROTOCOLS, HTTPS) == 0
            && setopt(easy, REDIR_PROTOCOLS, HTTPS) == 0
            && setopt(easy, FOLLOWLOCATION, 1 as c_long) == 0
            && setopt(easy, FAILONERROR, 1 as c_long) == 0
            && setopt(easy, TIMEOUT, 15 as c_long) == 0
            && setopt(easy, WRITEFUNCTION, collect as *const c_void) == 0
            && setopt(easy, WRITEDATA, (&raw mut body).cast::<c_void>()) == 0;
        let code = if ok { perform(easy) } else { -1 };
        let mut status: c_long = 0;
        if code == HTTP_ERROR {
            let _ = getinfo(easy, RESPONSE_CODE, &raw mut status);
        }
        cleanup(easy);
        if status == 403 || status == 429 {
            return Err(
                "GitHub is limiting requests from this network. Try again in an hour.".into(),
            );
        }
        if code != 0 {
            return Err("Could not reach GitHub. Check your connection and try again.".into());
        }
        Ok(body)
    }
}

impl Desktop {
    pub(super) fn update_click(&mut self) {
        // As on Windows, a private window never contacts GitHub.
        if self.private {
            self.toast("Updates aren't checked in a private window.");
            return;
        }
        if let Some(url) = self.updates.offer.clone() {
            self.open_uri(&url);
            return;
        }
        if self.updates.pending.is_some() {
            return;
        }
        let (send, recv) = mpsc::sync_channel(1);
        let started = std::thread::Builder::new()
            .name("fio-update-check".into())
            .spawn(move || {
                let _ = send
                    .send(fetch(LATEST).and_then(|body| judge(&body, env!("FIO_BUILD_VERSION"))));
                unsafe { g_main_context_wakeup(null_mut()) };
            });
        if started.is_ok() {
            self.updates.pending = Some(recv);
            self.ui.button_label("update", "Checking for updates…");
            self.ui.enable("update", false);
        }
    }

    pub(super) fn update_poll(&mut self) {
        let Some(answer) = self
            .updates
            .pending
            .as_ref()
            .and_then(|r| r.try_recv().ok())
        else {
            return;
        };
        self.updates.pending = None;
        self.ui.enable("update", true);
        match answer {
            Ok(Found::Current(v)) => {
                self.ui.button_label("update", "Check for updates");
                self.toast(&format!("Fio is up to date. {v} is the latest stable."));
            }
            Ok(Found::Newer { version, deb }) => {
                let mac = cfg!(target_os = "macos");
                if mac || deb.is_none() {
                    // No .deb for this computer: offer the release page.
                    self.ui
                        .button_label("update", &format!("Get Fio {version} (release page)"));
                    self.updates.offer = Some(RELEASES.to_owned());
                    self.toast(&if mac {
                        format!("Fio {version} is available. The Mac preview zip is on the release page.")
                    } else {
                        format!("Fio {version} is available. See the release page for its downloads.")
                    });
                } else {
                    self.ui
                        .button_label("update", &format!("Download Fio {version} (.deb)"));
                    self.updates.offer = Some(deb.unwrap_or_else(|| RELEASES.to_owned()));
                    self.toast(&format!(
                        "Fio {version} is available. Download it, then install it with apt."
                    ));
                }
            }
            Err(why) => {
                self.ui.button_label("update", "Check for updates");
                self.toast(&why);
            }
        }
    }

    fn open_uri(&mut self, url: &str) {
        if !self.show_uri(url) {
            self.toast("Could not open a browser. The download is on the Fio releases page.");
        }
    }

    fn show_uri(&self, uri: &str) -> bool {
        let Ok(uri) = CString::new(uri) else {
            return false;
        };
        unsafe { gtk_show_uri_on_window(self.ui.w("window"), uri.as_ptr(), 0, null_mut()) != 0 }
    }

    /// The links in About. The licenses installed with this copy open
    /// first; the project's page is for builds that carry none.
    pub(super) fn about_open(&mut self, which: &str) {
        const PROJECT: &str = "https://github.com/Nowalski/Fio";
        let (names, page): (&[&str], &str) = match which {
            "about_license" => (&["COPYING", "LICENSE"], "/blob/main/LICENSE"),
            "about_parts" => (
                &["copyright", "THIRD_PARTY.md"],
                "/blob/main/THIRD_PARTY.md",
            ),
            _ => (&[], ""),
        };
        let folder = if cfg!(target_os = "macos") {
            std::env::current_exe()
                .ok()
                .and_then(|exe| Some(exe.parent()?.parent()?.join("Resources")))
        } else {
            Some("/usr/share/doc/fio-player".into())
        };
        let file = folder.and_then(|dir| {
            let mut all = names.iter().map(|name| dir.join(name));
            all.find(|file| file.is_file())
        });
        self.ui.dismiss();
        let shown = file.is_some_and(|f| self.show_uri(&super::reveal::uri_text(&f)))
            || self.show_uri(&format!("{PROJECT}{page}"));
        if !shown {
            self.toast("Could not open this. It is also at github.com/Nowalski/Fio.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, assets: &[&str]) -> Vec<u8> {
        serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets": assets.iter().map(|n| serde_json::json!({
                "name": n,
                "browser_download_url": format!("https://github.com/Nowalski/Fio/releases/download/{tag}/{n}")
            })).collect::<Vec<_>>()
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn newer_stable_offers_its_debian_package() {
        let got = judge(
            &answer("v0.1.10", &["fio-player_0.1.10_amd64.deb", "x.msi"]),
            "0.1.9",
        );
        assert_eq!(
            got,
            Ok(Found::Newer {
                version: "0.1.10".into(),
                deb: Some(
                    "https://github.com/Nowalski/Fio/releases/download/v0.1.10/fio-player_0.1.10_amd64.deb"
                        .into()
                )
            })
        );
    }

    #[test]
    fn same_or_older_is_current_and_odd_answers_are_refused() {
        assert_eq!(
            judge(&answer("v0.1.9", &[]), "0.1.9"),
            Ok(Found::Current("0.1.9".into()))
        );
        assert_eq!(
            judge(&answer("v0.1.8", &[]), "0.1.9"),
            Ok(Found::Current("0.1.8".into()))
        );
        assert!(judge(&answer("nightly", &[]), "0.1.9").is_err());
        // The stable release of the version a nightly led up to is newer.
        assert_eq!(
            judge(&answer("v0.1.9", &[]), "0.1.9-nightly.2"),
            Ok(Found::Newer {
                version: "0.1.9".into(),
                deb: None
            })
        );
        assert_eq!(
            judge(&answer("v0.1.8", &[]), "0.1.9-nightly.2"),
            Ok(Found::Current("0.1.8".into()))
        );
        assert!(judge(b"<html>", "0.1.9").is_err());
        assert_eq!(
            judge(&answer("v0.2.0", &[]), "0.1.9"),
            Ok(Found::Newer {
                version: "0.2.0".into(),
                deb: None
            })
        );
    }
}

use super::*;
use url::Url;
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("FioUpdateUnit-{}", hex_nonce().unwrap()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn empty(&self) -> bool {
        fs::read_dir(&self.0).unwrap().next().is_none()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        // Only an exact empty directory created by this test may be removed.
        let _ = fs::remove_dir(&self.0);
    }
}
fn offer(content: &[u8], v: &str) -> Offer {
    let mut sha = [0u8; 32];
    sha.copy_from_slice(digest::digest(&digest::SHA256, content).as_ref());
    Offer {
        version: v.into(),
        channel: Channel::Stable,
        notes: String::new(),
        switch_track: false,
        page: Url::parse("https://github.com/Nowalski/Fio/releases").unwrap(),
        url: Url::parse("https://api.github.com/repos/Nowalski/Fio/releases/assets/1").unwrap(),
        sha,
        bytes: content.len() as u64,
        expires_unix: now() + 60,
    }
}

#[test]
fn rejects_bogus_or_cancelled_bytes_without_leaving_partial_files() {
    let work = Folder::new();
    let expected = b"Fixture";
    for body in [b"Changed".as_slice(), b"Fixture + oversized", expected] {
        let spec = offer(expected, "0.1.3");
        let result = download_with(work.0.clone(), spec, &mut |_, _| Ok(()), |_, sink| {
            sink(body)?;
            Ok(body.len() as u64)
        });
        assert!(result.is_err()); // wrong hash, too long, or not a real MSI
        assert!(
            work.empty(),
            "a failed package must not leave staging files"
        );
    }
    let result = download_with(
        work.0.clone(),
        offer(expected, "0.1.3"),
        &mut |_, _| Err(io::ErrorKind::Interrupted.into()),
        |_, sink| {
            sink(expected)?;
            Ok(expected.len() as u64)
        },
    );
    assert_eq!(
        result.err(),
        Some("Download cancelled. Nothing was installed.")
    );
    assert!(work.empty());
}

#[test]
fn real_locked_file_refuses_writer_and_rename_until_released() {
    let d = Folder::new();
    let file = d.0.join("verified.msi");
    let other = d.0.join("other.msi");
    fs::write(&file, b"file lock fixture").unwrap();
    let locked = lock_file(&file).unwrap();
    assert!(OpenOptions::new().write(true).open(&file).is_err());
    assert!(fs::rename(&file, &other).is_err());
    drop(locked);
    fs::rename(&file, &other).unwrap();
    fs::remove_file(other).unwrap();
    assert!(d.empty());
}

#[test]
#[ignore = "optional local test against the exact already released MSI; does not launch it"]
fn real_msi_staging_and_product_version_gate() {
    let path = PathBuf::from(std::env::var_os("FIO_QA_MSI_012").expect("packaged 0.1.2 MSI path"));
    let content = fs::read(path).unwrap();
    let d = Folder::new();
    let received = std::cell::Cell::new(0);
    let mut progress = |n: u64, total: u64| -> io::Result<()> {
        assert!(n >= received.get() && n <= total);
        received.set(n);
        Ok(())
    };
    let transmit = |_: &Offer, sink: &mut dyn FnMut(&[u8]) -> io::Result<()>| {
        for chunk in content.chunks(8192) {
            sink(chunk)?;
        }
        Ok(content.len() as u64)
    };
    let wrong = download_with(
        d.0.clone(),
        offer(&content, "0.1.3"),
        &mut progress,
        transmit,
    );
    assert_eq!(
        wrong.err(),
        Some("The verified file is not the expected Fio installer for this channel.")
    );
    assert!(d.empty());
    received.set(0);
    let good = download_with(
        d.0.clone(),
        offer(&content, "0.1.2"),
        &mut progress,
        transmit,
    )
    .unwrap();
    assert_eq!(received.get(), content.len() as u64);
    assert_eq!(good.version(), "0.1.2");
    assert!(good.recheck().is_ok());
    assert!(OpenOptions::new().write(true).open(&good.path).is_err());
    drop(good);
    assert!(d.empty());
}

#[test]
#[ignore = "requires the staged public MSI and its verified official numeric asset ID"]
fn anonymous_official_msi_transport_matches_verified_bytes() {
    let path = PathBuf::from(std::env::var_os("FIO_QA_MSI_012").expect("official MSI"));
    let a: u64 = std::env::var("FIO_QA_ASSET_012").unwrap().parse().unwrap();
    let data = fs::read(path).unwrap();
    let mut spec = offer(&data, "0.1.2");
    spec.url = Url::parse(&format!(
        "https://api.github.com/repos/Nowalski/Fio/releases/assets/{a}"
    ))
    .unwrap();
    let staged = download(spec, |_, _| Ok(())).expect("official anonymous package should stage");
    assert_eq!(staged.channel(), Channel::Stable);
    assert!(staged.recheck().is_ok());
}

#[test]
#[ignore = "starts only a disposable, staged QA product through the real Windows Installer client"]
fn real_qa_msi_upgrade_carries_locked_handles_to_windows_installer() {
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
    };
    let msi = PathBuf::from(std::env::var_os("FIO_QA_MSI_HANDOFF").expect("isolated installer"));
    let install =
        PathBuf::from(std::env::var_os("FIO_QA_INSTALL_ROOT").expect("isolated upgrade root"));
    assert!(
        msi.file_name()
            .unwrap()
            .to_string_lossy()
            .contains("Fio-Handoff-Isolated")
    );
    assert!(install.to_string_lossy().contains("handoff-qa-013"));
    let root = Folder::new();
    let staged = root.0.join("verified-qa.msi");
    fs::copy(msi, &staged).unwrap();
    let file = lock_file(&staged).unwrap();
    let mut chain = locked_parent_chain(&root.0).unwrap();
    let mut handles: Vec<HANDLE> = chain.iter().map(AsRawHandle::as_raw_handle).collect();
    handles.push(file.as_raw_handle());
    // Same implementation, executable, lock transfer, and UpgradeCode as a
    // normal launch. Only the isolated test executable can supply UI flags.
    let child =
        spawn_windows_installer(&staged, &handles, InstallMode::IsolatedQa(&install)).unwrap();
    drop(file);
    chain.clear();
    assert!(
        OpenOptions::new().write(true).open(&staged).is_err(),
        "the installer client must retain the source lock even when Fio exits"
    );
    assert_eq!(
        unsafe { WaitForSingleObject(child.0, 100000) },
        WAIT_OBJECT_0
    );
    let mut code = 1u32;
    assert_ne!(unsafe { GetExitCodeProcess(child.0, &mut code) }, 0);
    fs::remove_file(&staged).unwrap();
    assert_eq!(code, 0);
}

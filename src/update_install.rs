//! Stage a verifier-approved MSI without following filesystem links. Hold
//! non-write/non-delete handles through verification and transfer those same
//! locks to the full-path Windows Installer client during the handoff.
use super::{Channel, Offer, Request, get, now, payload_matches};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
            GetFileInformationByHandle,
        },
        System::{
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
            SystemInformation::GetSystemDirectoryW,
            Threading::{
                CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
                GetCurrentProcess, InitializeProcThreadAttributeList, OpenProcessToken,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION, STARTUPINFOEXW,
                UpdateProcThreadAttribute,
            },
        },
    },
    core::w,
};

const STABLE_CODE: &str = "{78702A5F-D676-4456-82F0-F3A265E049AE}";
const NIGHTLY_CODE: &str = "{3265DA00-447C-47B0-887F-472D8A4C0D94}";
const NAME_CAP: usize = 260;
const OPEN_ROOT_ERROR: &str = "Couldn't safely open the update folder. Nothing was installed.";
const CHANGED: &str = "The verified installer changed or expired. Check for updates again.";

pub struct Installer {
    dir: PathBuf,
    path: PathBuf,
    locks: Vec<File>,
    file: Option<File>,
    offer: Offer,
    launched: bool,
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

fn lock_directory(path: &Path) -> io::Result<File> {
    let handle = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = handle.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Unexpected update directory."));
    }
    Ok(handle)
}

fn locked_parent_chain(path: &Path) -> io::Result<Vec<File>> {
    // The installer command line uses an ordinary absolute DOS path, not a
    // network location, device path, alternate stream, or reparse point.
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir))
        || !parts.all(|c| matches!(c, Component::Normal(_)))
        || path
            .as_os_str()
            .encode_wide()
            .any(|x| x == 0 || x == b'"' as u16)
    {
        return Err(io::Error::other("Expected a local update directory."));
    }
    let mut directories: Vec<_> = path.ancestors().filter(|p| p.has_root()).collect();
    directories.reverse();
    directories.into_iter().map(lock_directory).collect()
}

fn lock_file(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut i) } == 0
        || !f.metadata()?.is_file()
        || i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || i.nNumberOfLinks != 1
    {
        return Err(io::Error::other("Unexpected update file."));
    }
    Ok(f)
}

fn hex_nonce() -> io::Result<String> {
    let mut value = [0u8; 16];
    SystemRandom::new()
        .fill(&mut value)
        .map_err(|_| io::Error::other("No Windows entropy."))?;
    Ok(value.iter().map(|n| format!("{n:02x}")).collect())
}

impl Installer {
    pub fn channel(&self) -> Channel {
        self.offer.channel
    }
    pub fn version(&self) -> &str {
        &self.offer.version
    }

    fn recheck(&self) -> Result<(), &'static str> {
        if now() >= self.offer.expires_unix {
            return Err(CHANGED);
        }
        let file = self.file.as_ref().ok_or(CHANGED)?;
        if file.metadata().map_err(|_| CHANGED)?.len() != self.offer.bytes {
            return Err(CHANGED);
        }
        let mut read = file.try_clone().map_err(|_| CHANGED)?;
        use std::io::{Seek, SeekFrom};
        read.seek(SeekFrom::Start(0)).map_err(|_| CHANGED)?;
        let mut hasher = digest::Context::new(&digest::SHA256);
        let mut size = 0;
        let mut slice = [0u8; 64 * 1024];
        loop {
            let n = read.read(&mut slice).map_err(|_| CHANGED)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > self.offer.bytes {
                return Err(CHANGED);
            }
            hasher.update(&slice[..n]);
        }
        if !payload_matches(&self.offer, size, &hasher.finish()) {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub fn launch(&mut self) -> Result<(), &'static str> {
        if self.launched || !is_installed() {
            return Err("This is the portable player or its installation couldn't be confirmed.");
        }
        if !unelevated() {
            return Err("Open Fio normally, not as administrator, to start a per-user upgrade.");
        }
        self.recheck()?;
        verify_msi(&self.path, self.channel(), self.version())?;
        let mut handles: Vec<HANDLE> = self.locks.iter().map(|f| f.as_raw_handle()).collect();
        handles.push(self.file.as_ref().ok_or(CHANGED)?.as_raw_handle());
        // The client keeps the checked file and each path container locked
        // even after Fio closes. No fallback to a shell, PATH, or elevation.
        start_windows_installer(&self.path, &handles)
            .map_err(|_| "Windows Installer couldn't start. Fio is still open.")?;
        self.launched = true;
        Ok(())
    }
}

impl Drop for Installer {
    fn drop(&mut self) {
        if !self.launched {
            // Only touch the two literal entries in this attempt's directory.
            // Other sessions' downloads and user files are never enumerated.
            drop(self.file.take());
            let _ = fs::remove_file(self.dir.join("download.partial"));
            let _ = fs::remove_file(&self.path);
            drop(self.locks.pop());
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

pub fn download(
    offer: Offer,
    mut progress: impl FnMut(u64, u64) -> io::Result<()>,
) -> Result<Installer, &'static str> {
    download_with(std::env::temp_dir(), offer, &mut progress, |spec, sink| {
        get(&spec.url, Request::Asset, spec.bytes, sink)
    })
}

fn download_with(
    root: PathBuf,
    offer: Offer,
    progress: &mut impl FnMut(u64, u64) -> io::Result<()>,
    fetch: impl FnOnce(&Offer, &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<u64>,
) -> Result<Installer, &'static str> {
    if now() >= offer.expires_unix {
        return Err("That update expired. Check again first.");
    }
    let locks = locked_parent_chain(&root).map_err(|_| OPEN_ROOT_ERROR)?;
    let dir = root.join(format!(
        "FioUpdate-{}",
        hex_nonce().map_err(|_| OPEN_ROOT_ERROR)?
    ));
    fs::create_dir(&dir).map_err(|_| OPEN_ROOT_ERROR)?;
    let path = dir.join(format!("Fio-{}-Setup-x64.msi", offer.version));
    let mut install = Installer {
        dir,
        path,
        locks,
        offer,
        file: None,
        launched: false,
    };
    install
        .locks
        .push(lock_directory(&install.dir).map_err(|_| OPEN_ROOT_ERROR)?);
    if install.path.as_os_str().encode_wide().count() >= NAME_CAP
        || install
            .path
            .as_os_str()
            .encode_wide()
            .any(|x| x == 0 || x == b'"' as u16)
    {
        return Err("The Windows update folder is too long. Download manually from GitHub.");
    }
    let temp = install.dir.join("download.partial");
    let inner = &install.offer;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&temp)
        .map_err(|_| OPEN_ROOT_ERROR)?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut bytes = 0u64;
    let received = fetch(inner, &mut |data| {
        if bytes.saturating_add(data.len() as u64) > inner.bytes {
            return Err(io::Error::other("Installer exceeds authenticated size."));
        }
        hash.update(data);
        file.write_all(data)?;
        bytes += data.len() as u64;
        progress(bytes, inner.bytes)
    })
    .map_err(|e| match e.kind() {
        io::ErrorKind::Interrupted => "Download cancelled. Nothing was installed.",
        io::ErrorKind::StorageFull => {
            "Not enough free space for the update. Nothing was installed."
        }
        io::ErrorKind::NotFound => "That build was replaced. Check for updates again.",
        _ => "Update download failed or was the wrong size. Try again.",
    })?;
    if !payload_matches(inner, received, &hash.finish()) {
        return Err(
            "The installer did not match the authenticated SHA-256 and size. Nothing was installed.",
        );
    }
    file.sync_all()
        .map_err(|_| "Couldn't finish writing the verified installer.")?;
    drop(file);
    fs::rename(&temp, &install.path).map_err(|_| "Couldn't stage the verified installer.")?;
    install.file = Some(lock_file(&install.path).map_err(|_| OPEN_ROOT_ERROR)?);
    install.recheck()?;
    verify_msi(&install.path, install.channel(), install.version())?;
    Ok(install)
}

fn marker(channel: Channel, field: &OsStr) -> Option<OsString> {
    let key = match channel {
        Channel::Stable => w!("Software\\FioProject\\Installer"),
        Channel::Nightly => w!("Software\\FioProject\\InstallerNightly"),
    };
    let name = wide(field);
    let mut result = [0u16; 2048];
    let mut bytes = std::mem::size_of_val(&result) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            result.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (rc == 0 && bytes >= 2).then(|| OsString::from_wide(&result[..bytes as usize / 2 - 1]))
}

pub fn is_installed() -> bool {
    let channel = Channel::installed();
    let Some(dir) = marker(channel, OsStr::new("InstalledDirectory")) else {
        return false;
    };
    if marker(channel, OsStr::new("InstalledVersion")).as_deref()
        != Some(OsStr::new(env!("FIO_BUILD_VERSION")))
    {
        return false;
    }
    let Ok(installed) = Path::new(&dir).join("FioPlayer.exe").canonicalize() else {
        return false;
    };
    std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .is_ok_and(|found| found == installed)
}

#[link(name = "msi")]
unsafe extern "system" {
    fn MsiOpenDatabaseW(path: *const u16, mode: *const u16, out: *mut u32) -> u32;
    fn MsiDatabaseOpenViewW(db: u32, sql: *const u16, view: *mut u32) -> u32;
    fn MsiViewExecute(view: u32, record: u32) -> u32;
    fn MsiViewFetch(view: u32, record: *mut u32) -> u32;
    fn MsiRecordGetStringW(record: u32, field: u32, out: *mut u16, len: *mut u32) -> u32;
    fn MsiCloseHandle(handle: u32) -> u32;
}
struct Msi(u32);
impl Drop for Msi {
    fn drop(&mut self) {
        unsafe {
            MsiCloseHandle(self.0);
        }
    }
}

fn verify_msi(path: &Path, track: Channel, expected: &str) -> Result<(), &'static str> {
    const INVALID: &str = "The verified file is not the expected Fio installer for this channel.";
    let path = wide(path.as_os_str());
    let mut db = Msi(0);
    unsafe {
        if MsiOpenDatabaseW(path.as_ptr(), null(), &mut db.0) != 0 {
            return Err(INVALID);
        }
    }
    let property = |name: &str| -> Result<String, &'static str> {
        let q = wide(OsStr::new(&format!(
            "SELECT `Value` FROM `Property` WHERE `Property` = '{name}'"
        )));
        let mut view = Msi(0);
        let mut row = Msi(0);
        let mut value = [0u16; 256];
        let mut len = value.len() as u32;
        unsafe {
            if MsiDatabaseOpenViewW(db.0, q.as_ptr(), &mut view.0) != 0
                || MsiViewExecute(view.0, 0) != 0
                || MsiViewFetch(view.0, &mut row.0) != 0
                || MsiRecordGetStringW(row.0, 1, value.as_mut_ptr(), &mut len) != 0
            {
                return Err(INVALID);
            }
        }
        String::from_utf16(&value[..len as usize]).map_err(|_| INVALID)
    };
    let v = crate::release_version::ReleaseVersion::parse(expected)
        .ok_or(INVALID)?
        .numeric();
    let msi_version = format!("{}.{}.{}", v[0], v[1], v[2]);
    let (name, code) = match track {
        Channel::Stable => ("Fio Player", STABLE_CODE),
        Channel::Nightly => ("Fio Player Nightly", NIGHTLY_CODE),
    };
    if property("ProductName")? != name
        || !property("UpgradeCode")?.eq_ignore_ascii_case(code)
        || property("ProductVersion")? != msi_version
    {
        return Err(INVALID);
    }
    Ok(())
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn unelevated() -> bool {
    unsafe {
        let mut token = Handle(null_mut());
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token.0) == 0 {
            return false;
        }
        let mut elevated = TOKEN_ELEVATION::default();
        let mut bytes = 0;
        GetTokenInformation(
            token.0,
            TokenElevation,
            (&raw mut elevated).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut bytes,
        ) != 0
            && elevated.TokenIsElevated == 0
    }
}

fn start_windows_installer(path: &Path, handles: &[HANDLE]) -> io::Result<()> {
    drop(spawn_windows_installer(
        path,
        handles,
        InstallMode::Interactive,
    )?);
    Ok(())
}
enum InstallMode<'a> {
    Interactive,
    #[cfg(test)]
    IsolatedQa(&'a Path),
    #[cfg(not(test))]
    #[allow(dead_code)]
    Never(std::marker::PhantomData<&'a ()>),
}
fn spawn_windows_installer(
    path: &Path,
    handles: &[HANDLE],
    mode: InstallMode<'_>,
) -> io::Result<Handle> {
    unsafe {
        let mut out = [0u16; 32768];
        let n = GetSystemDirectoryW(out.as_mut_ptr(), out.len() as u32) as usize;
        if n == 0 || n >= out.len() {
            return Err(io::Error::last_os_error());
        }
        let system = PathBuf::from(OsString::from_wide(&out[..n]));
        let program = system.join("msiexec.exe");
        let mut command = vec!['"' as u16];
        command.extend(program.as_os_str().encode_wide());
        command.extend(OsStr::new("\" /i \"").encode_wide());
        command.extend(path.as_os_str().encode_wide());
        command.extend(OsStr::new("\" /norestart").encode_wide());
        #[cfg(test)]
        if let InstallMode::IsolatedQa(folder) = mode {
            let value = format!(" /qn FIO_LOCAL_QA=1 INSTALLFOLDER=\"{}\"", folder.display());
            command.extend(OsStr::new(&value).encode_wide());
        }
        #[cfg(not(test))]
        let _ = mode;
        command.push(0);

        let mut inherited = Vec::with_capacity(handles.len());
        let parent = GetCurrentProcess();
        for &h in handles {
            let mut copy = Handle(null_mut());
            if DuplicateHandle(parent, h, parent, &mut copy.0, 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
                return Err(io::Error::last_os_error());
            }
            inherited.push(copy);
        }
        let handle_list: Vec<_> = inherited.iter().map(|h| h.0).collect();
        let mut bytes = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; bytes.div_ceil(std::mem::size_of::<usize>())];
        let attributes = storage.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(attributes, 1, 0, &mut bytes) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            if UpdateProcThreadAttribute(
                attributes,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handle_list.as_ptr().cast(),
                std::mem::size_of_val(handle_list.as_slice()),
                null_mut(),
                null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut si = STARTUPINFOEXW::default();
            si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            si.lpAttributeList = attributes;
            let mut info = PROCESS_INFORMATION::default();
            if CreateProcessW(
                wide(program.as_os_str()).as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT,
                null(),
                wide(system.as_os_str()).as_ptr(),
                &si.StartupInfo,
                &mut info,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            CloseHandle(info.hThread);
            Ok(Handle(info.hProcess))
        })();
        DeleteProcThreadAttributeList(attributes);
        result
    }
}

#[cfg(test)]
#[path = "update_install_tests.rs"]
mod tests;

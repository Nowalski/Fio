//! Windows file checks: fixed (or explicitly mapped) drives, no reparse
//! points or cloud placeholders, handle-verified file identity.
use super::SKIP_ATTRS;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    mem::{size_of, zeroed},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};
#[cfg(test)]
pub(super) use windows_sys::Win32::System::WindowsProgramming::{
    DRIVE_FIXED as FIXED, DRIVE_REMOTE as REMOTE,
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_SHARE_READ,
        FileIdInfo, GetDriveTypeW, GetFileInformationByHandle, GetFileInformationByHandleEx,
        GetFinalPathNameByHandleW,
    },
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE},
};

pub(super) fn skipped(meta: &Metadata) -> bool {
    meta.file_attributes() & SKIP_ATTRS != 0
}

pub(super) fn drive_allowed(kind: u32, allow_mapped: bool) -> bool {
    kind == DRIVE_FIXED || (allow_mapped && kind == DRIVE_REMOTE)
}

/// Inspect the drive and directory chain on the worker, never the UI.
pub(super) fn episode_folder(path: &Path, allow_mapped: bool) -> Option<(PathBuf, PathBuf)> {
    if !crate::media::path_in_scope(path) {
        return None;
    }
    let folder = path.parent()?;
    let mut components = folder.components();
    let Component::Prefix(prefix) = components.next()? else {
        return None;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return None,
    };
    if components.next()? != Component::RootDir {
        return None;
    }
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    if !drive_allowed(unsafe { GetDriveTypeW(root.as_ptr()) }, allow_mapped) {
        return None;
    }
    let mut checked = PathBuf::from(format!("{}:\\", char::from(drive)));
    for part in components {
        let Component::Normal(part) = part else {
            return None;
        };
        checked.push(part);
        let meta = fs::symlink_metadata(&checked).ok()?;
        if !meta.is_dir() || meta.file_attributes() & SKIP_ATTRS != 0 {
            return None;
        }
    }
    let target = fs::canonicalize(&checked).ok()?;
    Some((checked, target))
}

pub(crate) struct EpisodeFile {
    pub path: PathBuf,
    meta: Metadata,
    expected: PathBuf,
    pub(super) id: (u64, [u8; 16]),
}
impl EpisodeFile {
    pub(super) fn for_path(path: PathBuf, target_folder: &Path) -> Option<Self> {
        let expected = target_folder.join(path.file_name()?);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.file_attributes() & SKIP_ATTRS != 0 || meta.len() == 0 {
            return None;
        }
        // Briefly pin read-only to validate physical identity, then only
        // reacquire one such lock at a time when reading audio.
        let file = open_read(&path)?;
        let actual = file.metadata().ok()?;
        if actual.file_attributes() & SKIP_ATTRS != 0
            || !same_handle_path(&file, &expected)
            || crate::core::Identity::from_metadata(&actual)
                != crate::core::Identity::from_metadata(&meta)
            || crate::core::Identity::from_metadata(&actual).is_none()
        {
            return None;
        }
        Some(Self {
            path,
            id: file_id(&file)?,
            meta,
            expected,
        })
    }
    pub fn identity(&self) -> crate::core::Identity {
        // Creation requires a comparable file timestamp.
        crate::core::Identity::from_metadata(&self.meta).expect("episode identity")
    }
    pub fn pin(&self) -> Option<File> {
        let file = open_read(&self.path)?;
        let meta = file.metadata().ok()?;
        (meta.file_attributes() & SKIP_ATTRS == 0
            && same_handle_path(&file, &self.expected)
            && file_id(&file) == Some(self.id)
            && crate::core::Identity::from_metadata(&meta) == Some(self.identity()))
        .then_some(file)
    }
}

fn open_read(path: &Path) -> Option<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()
}

fn same_handle_path(file: &File, checked: &Path) -> bool {
    let mut out = vec![0u16; 32_768];
    let len = unsafe {
        GetFinalPathNameByHandleW(file.as_raw_handle(), out.as_mut_ptr(), out.len() as u32, 0)
    } as usize;
    if len == 0 || len >= out.len() {
        return false;
    }
    let Ok(actual) = String::from_utf16(&out[..len]) else {
        return false;
    };
    checked
        .to_str()
        .is_some_and(|known| same_windows_path(&actual, known))
}

pub(super) fn same_windows_path(actual: &str, expected: &str) -> bool {
    // Rust may remove the verbatim prefix from canonicalized UNC paths.
    fn comparable(s: &str) -> (bool, &str) {
        if let Some(tail) = s.strip_prefix(r"\\?\UNC\") {
            (true, tail)
        } else if let Some(tail) = s.strip_prefix(r"\\?\") {
            (false, tail)
        } else if let Some(tail) = s.strip_prefix(r"\\") {
            (true, tail)
        } else {
            (false, s)
        }
    }
    let (a_unc, a_path) = comparable(actual);
    let (b_unc, b_path) = comparable(expected);
    a_unc == b_unc && a_path.eq_ignore_ascii_case(b_path)
}

fn file_id(file: &File) -> Option<(u64, [u8; 16])> {
    let mut condition: FILE_ID_INFO = unsafe { zeroed() };
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&mut condition as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    } != 0
        && condition.FileId.Identifier != [0; 16]
    {
        return Some((condition.VolumeSerialNumber, condition.FileId.Identifier));
    }

    // Some SMB implementations support only Win32's legacy 64-bit index.
    let mut old: BY_HANDLE_FILE_INFORMATION = unsafe { zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut old) } == 0 {
        return None;
    }
    let index = (u64::from(old.nFileIndexHigh) << 32) | u64::from(old.nFileIndexLow);
    if index == 0 {
        return None;
    }
    let mut id = [0xff; 16];
    id[..8].copy_from_slice(&index.to_le_bytes());
    Some((u64::from(old.dwVolumeSerialNumber), id))
}

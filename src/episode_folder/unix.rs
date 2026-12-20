//! Linux file checks: no symbolic links anywhere in the folder chain,
//! network or FUSE mounts only on an explicit scan, and an identity
//! (device, inode, size, modification time) checked again before reading.
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::BufRead,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

/// `O_NOFOLLOW`: refuse to open a symbolic link as the final component.
/// The value differs between kernels and Linux architectures.
#[cfg(target_os = "macos")]
pub(crate) const O_NOFOLLOW: i32 = 0x100;
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
pub(crate) const O_NOFOLLOW: i32 = 0o100000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
pub(crate) const O_NOFOLLOW: i32 = 0o400000;

/// File systems whose reads may block on a server or a user-space daemon.
/// Unknown FUSE file systems (sshfs, rclone, gvfs) count as remote.
pub(crate) fn remote_type(kind: &str) -> bool {
    kind.starts_with("fuse")
        || matches!(
            kind,
            "nfs"
                | "nfs4"
                | "cifs"
                | "smb3"
                | "smbfs"
                | "9p"
                | "afs"
                | "ceph"
                | "glusterfs"
                | "davfs"
                | "ncpfs"
                | "afpfs"
                | "webdav"
                | "macfuse"
                | "osxfuse"
                | "coda"
                | "lustre"
                | "orangefs"
        )
}

/// Decode the octal escapes the kernel uses in mountinfo paths.
fn unescape(field: &str) -> String {
    let b = field.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// File-system type of the mount that contains `path`, from one mountinfo
/// listing. The longest mount point that is a path prefix wins.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn mount_type_in(mountinfo: impl BufRead, path: &Path) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for line in mountinfo.lines().map_while(Result::ok) {
        // id parent major:minor root mount-point options [optional...] - type source super
        let mut fields = line.split(' ');
        let Some(point) = fields.nth(4).map(unescape) else {
            continue;
        };
        let Some(kind) = line.split(" - ").nth(1).and_then(|t| t.split(' ').next()) else {
            continue;
        };
        if Path::new(&point) == Path::new("/") || path.starts_with(&point) {
            let depth = Path::new(&point).components().count();
            if best.as_ref().is_none_or(|(d, _)| depth >= *d) {
                best = Some((depth, kind.to_owned()));
            }
        }
    }
    best.map(|(_, kind)| kind)
}

/// `Some(true)` for a network/FUSE mount, `Some(false)` for a local one,
/// `None` when the mount table can't be read (treated as not allowed).
#[cfg(target_os = "linux")]
pub(crate) fn on_remote_mount(path: &Path) -> Option<bool> {
    let file = File::open("/proc/self/mountinfo").ok()?;
    mount_type_in(std::io::BufReader::new(file), path).map(|kind| remote_type(&kind))
}

/// macOS has no mount table file: ask `statfs` about the path itself.
#[cfg(target_os = "macos")]
pub(crate) fn on_remote_mount(path: &Path) -> Option<bool> {
    use std::os::unix::ffi::OsStrExt;
    /// Darwin's 64-bit-inode `struct statfs` (the only one on arm64).
    #[repr(C)]
    struct StatFs {
        f_bsize: u32,
        f_iosize: i32,
        f_blocks: u64,
        f_bfree: u64,
        f_bavail: u64,
        f_files: u64,
        f_ffree: u64,
        f_fsid: [i32; 2],
        f_owner: u32,
        f_type: u32,
        f_flags: u32,
        f_fssubtype: u32,
        f_fstypename: [u8; 16],
        f_mntonname: [u8; 1024],
        f_mntfromname: [u8; 1024],
        f_flags_ext: u32,
        f_reserved: [u32; 7],
    }
    unsafe extern "C" {
        fn statfs(path: *const std::ffi::c_char, buf: *mut StatFs) -> i32;
    }
    const _: () = assert!(size_of::<StatFs>() == 2168);
    const MNT_LOCAL: u32 = 0x1000;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut info: StatFs = unsafe { std::mem::zeroed() };
    if unsafe { statfs(name.as_ptr(), &mut info) } != 0 {
        return None;
    }
    let kind = &info.f_fstypename;
    let kind = String::from_utf8_lossy(&kind[..kind.iter().position(|b| *b == 0).unwrap_or(16)]);
    Some(info.f_flags & MNT_LOCAL == 0 || remote_type(&kind))
}

pub(super) fn skipped(_meta: &Metadata) -> bool {
    false
}

/// Inspect the directory chain on the worker, never the UI.
pub(super) fn episode_folder(path: &Path, allow_mapped: bool) -> Option<(PathBuf, PathBuf)> {
    if !crate::media::path_in_scope(path) {
        return None;
    }
    let folder = path.parent()?;
    let mut checked = PathBuf::from("/");
    for part in folder.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => {
                checked.push(name);
                let meta = fs::symlink_metadata(&checked).ok()?;
                if !meta.is_dir() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let remote = on_remote_mount(&checked)?;
    if remote && !allow_mapped {
        return None;
    }
    Some((checked.clone(), checked))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    dev: u64,
    ino: u64,
    len: u64,
    modified: (i64, i64),
}

impl Identity {
    pub(crate) fn from_metadata(meta: &Metadata) -> Self {
        Self {
            dev: meta.dev(),
            ino: meta.ino(),
            len: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        }
    }
}

pub(crate) struct EpisodeFile {
    pub path: PathBuf,
    identity: Identity,
    pub(super) id: (u64, [u8; 16]),
}

fn open_read(path: &Path) -> Option<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW)
        .open(path)
        .ok()
}

impl EpisodeFile {
    pub(super) fn for_path(path: PathBuf, _target_folder: &Path) -> Option<Self> {
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        let file = open_read(&path)?;
        let actual = file.metadata().ok()?;
        let identity = Identity::from_metadata(&meta);
        if !actual.is_file() || Identity::from_metadata(&actual) != identity {
            return None;
        }
        let mut id = [0u8; 16];
        id[..8].copy_from_slice(&meta.ino().to_le_bytes());
        Some(Self {
            path,
            identity,
            id: (meta.dev(), id),
        })
    }

    /// Reopen and confirm it is still the same unchanged file.
    pub fn pin(&self) -> Option<File> {
        let file = open_read(&self.path)?;
        let meta = file.metadata().ok()?;
        (meta.is_file() && Identity::from_metadata(&meta) == self.identity).then_some(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTS: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
40 22 0:41 / /mnt/nas rw,relatime shared:20 - cifs //nas/media rw
41 22 0:42 / /media/My\\040Disk rw - exfat /dev/sdb1 rw
42 40 0:43 / /mnt/nas/local rw - ext4 /dev/sdc1 rw
43 22 0:44 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw
";

    #[test]
    fn longest_mount_prefix_decides_the_file_system() {
        let kind = |p: &str| mount_type_in(MOUNTS.as_bytes(), Path::new(p));
        assert_eq!(kind("/home/a/Show/S01E01.mkv").as_deref(), Some("ext4"));
        assert_eq!(kind("/mnt/nas/Show/S01E01.mkv").as_deref(), Some("cifs"));
        assert_eq!(kind("/mnt/nas/local/S01E01.mkv").as_deref(), Some("ext4"));
        assert_eq!(kind("/media/My Disk/S01E01.mkv").as_deref(), Some("exfat"));
        // A sibling whose name only starts with the mount point is not inside it.
        assert_eq!(kind("/mnt/nasty/S01E01.mkv").as_deref(), Some("ext4"));
        assert!(remote_type("cifs") && remote_type("nfs4") && remote_type("fuse.gvfsd-fuse"));
        assert!(!remote_type("ext4") && !remote_type("btrfs") && !remote_type("exfat"));
    }

    #[test]
    fn local_folder_chain_is_accepted_and_links_are_not() {
        let base = std::env::temp_dir().join(format!("fio-episodes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("real")).unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
        let file = base.join("real/Show S01E01.mkv");
        fs::write(&file, b"x").unwrap();
        if on_remote_mount(&base) == Some(false) {
            assert!(episode_folder(&file, false).is_some());
        }
        assert!(episode_folder(&base.join("link/Show S01E01.mkv"), true).is_none());
        assert!(episode_folder(Path::new("relative/Show S01E01.mkv"), true).is_none());
        let episode = EpisodeFile::for_path(file.clone(), &base).unwrap();
        assert!(episode.pin().is_some());
        fs::write(&file, b"changed").unwrap();
        assert!(episode.pin().is_none());
        std::os::unix::fs::symlink(&file, base.join("real/Show S01E02.mkv")).unwrap();
        assert!(EpisodeFile::for_path(base.join("real/Show S01E02.mkv"), &base).is_none());
        let _ = fs::remove_dir_all(&base);
    }
}

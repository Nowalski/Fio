//! Linux and macOS: a FIFO inside a freshly created owner-only (0700) directory. Only
//! this process knows the random name; nothing is written to disk, and the
//! directory is removed when the pipe is dropped.
use super::{
    ALLOW_SAMPLE_DRIFT, CaptureState, HEADER_SIZE, IntroPcmError, MAX_PCM_BYTES, PIPE_BUFFER,
    media_format_bytes,
};
use std::{
    ffi::{CString, c_char},
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// The flag values differ between kernels (and Linux architectures).
#[cfg(target_os = "macos")]
const O_NONBLOCK: i32 = 0x4;
#[cfg(target_os = "macos")]
const O_NOFOLLOW: i32 = 0x100;
#[cfg(target_os = "linux")]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const O_NOFOLLOW: i32 = 0o100000;
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const O_NOFOLLOW: i32 = 0o400000;

unsafe extern "C" {
    fn mkfifo(path: *const c_char, mode: u32) -> i32;
}

pub(super) struct Pipe {
    dir: PathBuf,
    reader: File,
}

fn private_dir() -> Result<PathBuf, IntroPcmError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    for _ in 0..8 {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!(
            "fio-intro-{}-{:x}-{n}",
            std::process::id(),
            nanos ^ u128::from(n).rotate_left(64)
        ));
        // create() fails if anything already exists at this name.
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(_) => break,
        }
    }
    Err(IntroPcmError::DecoderUnavailable)
}

impl Pipe {
    pub(super) fn create() -> Result<(Self, String), IntroPcmError> {
        let dir = private_dir()?;
        let fifo = dir.join("pcm");
        let cleanup = |e| {
            let _ = fs::remove_dir_all(&dir);
            e
        };
        let name = CString::new(fifo.as_os_str().as_bytes())
            .map_err(|_| cleanup(IntroPcmError::DecoderUnavailable))?;
        if unsafe { mkfifo(name.as_ptr(), 0o600) } != 0 {
            return Err(cleanup(IntroPcmError::DecoderUnavailable));
        }
        // A non-blocking reader opens at once; the decoder's writer can
        // then open without waiting.
        let reader = OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK | O_NOFOLLOW)
            .open(&fifo)
            .map_err(|_| cleanup(IntroPcmError::DecoderUnavailable))?;
        let path = fifo
            .to_str()
            .ok_or(IntroPcmError::DecoderUnavailable)
            .map_err(cleanup)?
            .to_owned();
        Ok((Self { dir, reader }, path))
    }

    pub(super) fn drain(
        &self,
        cancel: &AtomicBool,
        state: &CaptureState,
        until: Instant,
    ) -> Result<Vec<u8>, IntroPcmError> {
        let mut pcm = Vec::new();
        let mut buf = [0u8; PIPE_BUFFER];
        let mut reader = &self.reader;
        loop {
            if cancel.load(Ordering::Relaxed) || state.stop.load(Ordering::Acquire) {
                return Err(IntroPcmError::Cancelled);
            }
            if Instant::now() >= until {
                return Err(IntroPcmError::Timeout);
            }
            let limit = state.byte_limit.load(Ordering::Acquire);
            if limit > 0 && pcm.len() >= limit {
                pcm.truncate(limit);
                state.enough.store(true, Ordering::Release);
                return Ok(pcm);
            }
            if limit > pcm.capacity() {
                pcm.reserve_exact(limit - pcm.len());
            }
            let remaining = if limit == 0 {
                HEADER_SIZE + MAX_PCM_BYTES - pcm.len()
            } else {
                limit - pcm.len()
            };
            if remaining == 0 {
                return Err(IntroPcmError::InvalidAudio);
            }
            let finished = state.finished.load(Ordering::Acquire);
            match reader.read(&mut buf[..remaining.min(PIPE_BUFFER)]) {
                Ok(0) | Err(_) if finished => {
                    // The decoder is gone; everything it wrote has been read.
                    return if pcm.is_empty() {
                        Err(IntroPcmError::NoAudio)
                    } else {
                        Ok(pcm)
                    };
                }
                Ok(read) if read > 0 => {
                    if pcm.len() + read > HEADER_SIZE + MAX_PCM_BYTES + ALLOW_SAMPLE_DRIFT * 2 {
                        return Err(IntroPcmError::InvalidAudio);
                    }
                    pcm.extend_from_slice(&buf[..read]);
                    continue;
                }
                // No writer yet / writer closed (0), or nothing buffered.
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(IntroPcmError::InvalidAudio),
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Explicit local files only: absolute path, no symbolic link in the chain,
/// a regular file with a known media signature, and a network or FUSE
/// mount only when the viewer asked for this scan.
pub(super) fn local_format(path: &Path, allow_mapped: bool) -> Result<&'static str, IntroPcmError> {
    let bad = IntroPcmError::UnsupportedLocalFile;
    if !crate::media::path_in_scope(path) {
        return Err(bad);
    }
    let mut checked = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => {
                checked.push(name);
                if fs::symlink_metadata(&checked)
                    .map_err(|_| bad)?
                    .file_type()
                    .is_symlink()
                {
                    return Err(bad);
                }
            }
            _ => return Err(bad),
        }
    }
    if !fs::symlink_metadata(path).map_err(|_| bad)?.is_file() {
        return Err(bad);
    }
    match crate::episode_folder::on_remote_mount(path) {
        Some(false) => {}
        Some(true) if allow_mapped => {}
        _ => return Err(bad),
    }
    let mut front = Vec::with_capacity(600);
    OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW)
        .open(path)
        .map_err(|_| bad)?
        .take(600)
        .read_to_end(&mut front)
        .map_err(|_| bad)?;
    media_format_bytes(&front).ok_or(bad)
}

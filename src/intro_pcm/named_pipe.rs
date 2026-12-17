//! Windows: a random, unadvertised, inbound-only named pipe that rejects
//! remote clients and checks the writer is this process.
use super::{
    ALLOW_SAMPLE_DRIFT, CaptureState, HEADER_SIZE, IntroPcmError, MAX_PCM_BYTES, PIPE_BUFFER,
    media_format_bytes,
};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    ffi::c_void,
    fs::{self, File},
    io::Read,
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        mode: u32,
        kind: u32,
        instances: u32,
        output_buf: u32,
        input_buf: u32,
        default_timeout: u32,
        security: *const c_void,
    ) -> HANDLE;
    fn ConnectNamedPipe(pipe: HANDLE, overlapped: *mut c_void) -> i32;
    fn PeekNamedPipe(
        pipe: HANDLE,
        buffer: *mut c_void,
        size: u32,
        read: *mut u32,
        bytes: *mut u32,
        remaining: *mut u32,
    ) -> i32;
    fn ReadFile(
        file: HANDLE,
        buffer: *mut c_void,
        count: u32,
        read: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn GetNamedPipeClientProcessId(pipe: HANDLE, pid: *mut u32) -> i32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}

// The handle is owned by exactly one value, sent to the reader thread before
// it is used there, never borrowed across threads, and closed exactly once.
pub(super) struct Pipe(usize);
impl Pipe {
    fn raw(&self) -> HANDLE {
        self.0 as HANDLE
    }

    pub(super) fn create() -> Result<(Self, String), IntroPcmError> {
        let mut random = [0u8; 16];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| IntroPcmError::DecoderUnavailable)?;
        let name = format!(r"\\.\pipe\Fio.Intro.{:032x}", u128::from_le_bytes(random));
        let name_wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        // PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE.
        // One read-only, non-inheritable server, random unadvertised name,
        // PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS; no persisted bytes.
        let raw = unsafe {
            CreateNamedPipeW(
                name_wide.as_ptr(),
                1 | 0x0008_0000,
                1 | 8,
                1,
                0,
                PIPE_BUFFER as u32,
                0,
                std::ptr::null(),
            )
        };
        if raw.is_null() || raw == (-1isize as HANDLE) {
            return Err(IntroPcmError::DecoderUnavailable);
        }
        let pipe = Self(raw as usize);
        let connected = unsafe { ConnectNamedPipe(raw, std::ptr::null_mut()) };
        // ERROR_PIPE_CONNECTED / ERROR_PIPE_LISTENING.
        if connected == 0 && !matches!(unsafe { GetLastError() }, 535 | 536) {
            return Err(IntroPcmError::DecoderUnavailable);
        }
        Ok((pipe, name))
    }

    pub(super) fn drain(
        &self,
        cancel: &AtomicBool,
        state: &CaptureState,
        until: Instant,
    ) -> Result<Vec<u8>, IntroPcmError> {
        let mut pcm = Vec::new();
        let mut checked_peer = false;
        let mut buf = [0u8; PIPE_BUFFER];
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
            // Grow once to the known bound instead of doubling up to it.
            if limit > pcm.capacity() {
                pcm.reserve_exact(limit - pcm.len());
            }
            let mut available = 0;
            let ready = unsafe {
                PeekNamedPipe(
                    self.raw(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            };
            if ready == 0 {
                let error = unsafe { GetLastError() };
                if matches!(error, 109 | 232 | 233) && !pcm.is_empty() {
                    return Ok(pcm);
                }
                if !matches!(error, 109 | 230 | 232 | 233 | 536) {
                    return Err(IntroPcmError::InvalidAudio);
                }
                if state.finished.load(Ordering::Acquire) {
                    return if pcm.is_empty() {
                        Err(IntroPcmError::NoAudio)
                    } else {
                        Ok(pcm)
                    };
                }
            } else if available > 0 {
                if !checked_peer {
                    let mut pid = 0;
                    let known = unsafe { GetNamedPipeClientProcessId(self.raw(), &mut pid) };
                    if known == 0 || pid != std::process::id() {
                        return Err(IntroPcmError::InvalidAudio);
                    }
                    checked_peer = true;
                }
                let mut read = 0;
                let remaining = if limit == 0 {
                    HEADER_SIZE + MAX_PCM_BYTES - pcm.len()
                } else {
                    limit - pcm.len()
                };
                if remaining == 0 {
                    return Err(IntroPcmError::InvalidAudio);
                }
                let count = available.min(buf.len() as u32).min(remaining as u32);
                let got = unsafe {
                    ReadFile(
                        self.raw(),
                        buf.as_mut_ptr().cast(),
                        count,
                        &mut read,
                        std::ptr::null_mut(),
                    )
                };
                if got == 0 || read > count {
                    return Err(IntroPcmError::InvalidAudio);
                }
                if pcm.len() + read as usize > HEADER_SIZE + MAX_PCM_BYTES + ALLOW_SAMPLE_DRIFT * 2
                {
                    return Err(IntroPcmError::InvalidAudio);
                }
                pcm.extend_from_slice(&buf[..read as usize]);
                continue;
            }
            // Only the decoder holds the write end. Stop normally closes it;
            // the flag also ends cases where an output was never opened.
            if state.finished.load(Ordering::Acquire) {
                return if pcm.is_empty() {
                    Err(IntroPcmError::NoAudio)
                } else {
                    Ok(pcm)
                };
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.raw());
        }
    }
}

pub(super) fn local_format(path: &Path, allow_mapped: bool) -> Result<&'static str, IntroPcmError> {
    let bad = IntroPcmError::UnsupportedLocalFile;
    if !crate::media::path_in_scope(path) {
        return Err(bad);
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(bad);
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return Err(bad),
    };
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // Allow mapped drives only on an explicit scan.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if !(matches!(kind, 2 | 3) || allow_mapped && kind == 4) {
        return Err(bad);
    }
    let mut checked = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => checked.push(part.as_os_str()),
            Component::Normal(name) => {
                checked.push(name);
                // Reject symbolic links, junctions, and other reparse points
                // before following any of them. No recursive directory scan.
                if fs::symlink_metadata(&checked)
                    .map_err(|_| bad)?
                    .file_attributes()
                    & crate::episode_folder::SKIP_ATTRS
                    != 0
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
    // A known signature with an explicit demuxer prevents disguised
    // playlists, shortcuts, scripts, device streams, and demuxer guessing.
    let mut front = Vec::with_capacity(600);
    File::open(path)
        .map_err(|_| bad)?
        .take(600)
        .read_to_end(&mut front)
        .map_err(|_| bad)?;
    media_format_bytes(&front).ok_or(bad)
}

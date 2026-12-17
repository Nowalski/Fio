//! Native Explorer drops for Frame Lab. Inspect every requested clip before
//! changing either lane; never feed a partially accepted selection to the queue.
use super::*;
use crate::mpv::{Api, EndFile, Player, StartFile};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const READY: u32 = WM_APP + 48;
const ONE_OR_TWO: &str = "Choose one or two videos. No clips changed.";
const LOCAL_ONLY: &str =
    "Choose video files from a local or mapped drive, not folders, audio or playlists.";
const INVALID: &str = "Could not read a video frame. No clips changed.";
const CHANGED: &str = "The selection changed. Please drop your clips again.";
const NEED_A: &str = "Open video A first, or drop both videos together.";

#[derive(Default)]
pub(super) struct State {
    probe: Option<Probe>,
    review: Option<Plan>,
    waiting: Option<(u64, PathBuf)>,
    pub(super) error: Option<&'static str>,
}

impl State {
    pub(super) fn reviewing(&self) -> bool {
        self.review.is_some()
    }
    pub(super) fn cancel_review(&mut self) {
        self.review = None;
    }
    pub(super) fn leave_lab(&mut self) {
        if let Some(probe) = &self.probe {
            probe.cancel.store(true, Ordering::Release);
        }
        self.error = None;
    }
    pub(super) fn hint(&self, has_a: bool, has_b: bool) -> &'static str {
        if let Some(error) = self.error {
            error
        } else if self.probe.is_some() {
            "Checking video files..."
        } else if self.waiting.is_some() {
            "Opening split view..."
        } else if !has_a {
            "Drop two videos together for a side-by-side comparison."
        } else if has_b {
            "Drop one video to replace B, or two to replace both."
        } else {
            "Drop one video for B, or two for a new split."
        }
    }
}

struct Probe {
    rx: Receiver<Result<Plan, &'static str>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Plan {
    generation: u64,
    previous_b: Option<PathBuf>,
    a: Option<Clip>,
    b: Clip,
}

struct Clip {
    path: PathBuf,
    len: u64,
    modified: std::time::SystemTime,
    mapped: bool,
    _pin: Option<std::fs::File>,
}

impl Clip {
    fn identify(path: &Path) -> Result<Self, &'static str> {
        use crate::media;
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        if !media::extension(path, media::VIDEO) {
            return Err(LOCAL_ONLY);
        }
        let mapped = preview::checked_drive_file(path, true).ok_or(LOCAL_ONLY)?;
        if !media::explicit_file(path) {
            return Err(LOCAL_ONLY);
        }
        // Keep explicitly selected remote clips pinned read-only through
        // review. Don't re-probe an SMB path from the UI message handler.
        let pin = if mapped {
            Some(
                std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(FILE_SHARE_READ)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(path)
                    .map_err(|_| CHANGED)?,
            )
        } else {
            None
        };
        let meta = match &pin {
            Some(file) => file.metadata(),
            None => std::fs::metadata(path),
        }
        .map_err(|_| CHANGED)?;
        if !meta.is_file() || meta.file_attributes() & crate::episode_folder::SKIP_ATTRS != 0 {
            return Err(LOCAL_ONLY);
        }
        Ok(Self {
            path: path.to_owned(),
            len: meta.len(),
            modified: meta.modified().map_err(|_| CHANGED)?,
            mapped,
            _pin: pin,
        })
    }

    // Use the same muted, script-free, no-references decoder as timeline
    // previews. A filename alone is not proof: even .mp4 can be audio-only.
    fn check(&self, cancel: &AtomicBool) -> Result<(), &'static str> {
        let player = Player::new_preview(Api::load().map_err(|_| INVALID)?).map_err(|_| INVALID)?;
        let expected = player.open_preview(&self.path, 0.).map_err(|_| INVALID)?;
        let limit = Instant::now() + Duration::from_secs(3);
        let mut started = false;
        let mut loaded = false;
        while !cancel.load(Ordering::Relaxed) && Instant::now() < limit {
            let event = unsafe { &*(player.api.mpv_wait_event)(player.raw, 0.016) };
            match event.id {
                6 if !event.data.is_null() => {
                    started = unsafe { (*event.data.cast::<StartFile>()).entry } == expected;
                    loaded = false;
                }
                7 if !event.data.is_null() => {
                    let end = unsafe { &*event.data.cast::<EndFile>() };
                    if end.entry == expected && matches!(end.reason, 4 | 5) {
                        return Err(INVALID);
                    }
                }
                8 if started => {
                    loaded = player
                        .read_node("track-list", |list| {
                            list.array().iter().take(128).any(|row| {
                                let flagged = |key| row.item(key).is_some_and(|v| v.flag());
                                row.item("type").and_then(|v| v.as_str()) == Some("video")
                                    && flagged("selected")
                                    && !flagged("image")
                                    && !flagged("albumart")
                            })
                        })
                        .unwrap_or(false);
                    if !loaded {
                        return Err(INVALID);
                    }
                }
                21 if started && loaded => {
                    if player.number("width").is_some_and(|n| n > 0.)
                        && player.number("height").is_some_and(|n| n > 0.)
                    {
                        return Ok(());
                    }
                    return Err(INVALID);
                }
                _ => {}
            }
        }
        Err(INVALID)
    }
}

fn lanes<'a>(
    files: &'a [PathBuf],
    current: Option<&Path>,
) -> Result<(Option<&'a Path>, &'a Path), &'static str> {
    let (a, b) = match files {
        [b] if current.is_some() => (None, b.as_path()),
        [_] => return Err(NEED_A),
        [a, b] => (Some(a.as_path()), b.as_path()),
        _ => return Err(ONE_OR_TWO),
    };
    if a.or(current)
        .is_some_and(|path| path.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
    {
        return Err("Choose two different video files.");
    }
    Ok((a, b))
}

fn preflight(
    files: Vec<PathBuf>,
    current: Option<PathBuf>,
    previous_b: Option<PathBuf>,
    generation: u64,
    cancel: &AtomicBool,
) -> Result<Plan, &'static str> {
    let (a, b) = lanes(&files, current.as_deref())?;
    let a = a.map(Clip::identify).transpose()?;
    let b = Clip::identify(b)?;
    for clip in a.iter().chain([&b]) {
        if cancel.load(Ordering::Relaxed) {
            return Err(CHANGED);
        }
        clip.check(cancel)?;
    }
    Ok(Plan {
        generation,
        previous_b,
        a,
        b,
    })
}

// All HDROPs, including malformed and rejected ones, are finished once.
// Non-Lab drops still use the ordinary queue/subtitle importer.
pub(super) unsafe fn handle(hd: HDROP, tool: bool, append: bool) {
    let lab = tool || inspect(|a| a.drawer == Drawer::Lab && !append).unwrap_or(false);
    let count = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
    let result = if lab && !(1..=2).contains(&count) {
        Err(ONE_OR_TWO)
    } else {
        (0..count)
            .map(|i| {
                let n = DragQueryFileW(hd, i, null_mut(), 0);
                if !(1..=32767).contains(&n) {
                    return Err(LOCAL_ONLY);
                }
                let mut buf = vec![0; n as usize + 1];
                if DragQueryFileW(hd, i, buf.as_mut_ptr(), n + 1) != n {
                    return Err(LOCAL_ONLY);
                }
                String::from_utf16(&buf[..n as usize])
                    .map(PathBuf::from)
                    .map_err(|_| LOCAL_ONLY)
            })
            .collect::<Result<Vec<_>, _>>()
    };
    DragFinish(hd);
    mutate(|a| {
        if a.drawer == Drawer::ReviewExit {
            return;
        }
        if lab {
            if a.drawer != Drawer::Lab {
                return;
            }
            // A subtitle on the player surface is still a sidecar, never a
            // comparison. The separate Lab window only accepts video clips.
            if !tool
                && let Ok(files) = &result
                && let [path] = files.as_slice()
                && core::is_sub(path)
            {
                a.open_sidecar(path, false);
                return;
            }
            if a.lab_drop.probe.is_some() || a.lab_drop.waiting.is_some() {
                a.notify("Frame Lab is still opening clips.");
                return;
            }
            if let Err(message) = result.and_then(|files| a.start_lab_drop(files)) {
                a.lab_feedback(Some(message));
            }
        } else if let Ok(files) = result {
            a.scan(files, append, false);
        } else {
            a.notify("Could not read the dropped files.");
        }
    });
}

impl App {
    fn lab_feedback(&mut self, error: Option<&'static str>) {
        if self.drawer == Drawer::Lab {
            self.lab_drop.error = error;
            let caption = if let Some(message) = error {
                format!("Frame Lab  \u{b7}  Fio: {message}")
            } else {
                "Frame Lab  \u{b7}  Fio".to_owned()
            };
            unsafe {
                SetWindowTextW(self.tool.hwnd, wide(&caption).as_ptr());
            }
            self.repaint_tool();
        } else if let Some(message) = error {
            self.notify(message);
        }
    }

    fn start_lab_drop(&mut self, files: Vec<PathBuf>) -> Result<(), &'static str> {
        if self.dead || self.closing || self.job.is_some() || self.loading || !self.ready {
            return Err("Wait for the current clip to finish opening.");
        }
        let current = self
            .queue
            .playing()
            .filter(|_| self.loaded && self.info.motion_video() && self.stream.is_none())
            .map(Path::to_owned);
        lanes(&files, current.as_deref())?;
        let generation = self.source_generation;
        let previous_b = self.compare.as_ref().map(|b| b.path.clone());
        let hwnd = self.hwnd as usize;
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = cancel.clone();
        thread::Builder::new()
            .name("fio-lab-probe".into())
            .spawn(move || {
                let result = preflight(files, current, previous_b, generation, &worker);
                if tx.send(result).is_ok() {
                    unsafe {
                        PostMessageW(hwnd as _, READY, 0, 0);
                    }
                }
            })
            .map_err(|_| "Could not start a video check. Please retry.")?;
        self.lab_drop.probe = Some(Probe { rx, cancel });
        self.lab_feedback(None);
        Ok(())
    }

    fn same_lab_session(&self, plan: &Plan) -> bool {
        self.drawer == Drawer::Lab
            && !self.closing
            && !self.dead
            && !self.loading
            && self.job.is_none()
            && self.source_generation == plan.generation
            && self.compare.as_ref().map(|b| &b.path) == plan.previous_b.as_ref()
            && (plan.a.is_some()
                || (self.loaded && self.info.motion_video() && self.stream.is_none()))
    }

    pub(super) fn finish_lab_drop(&mut self) {
        let Some(probe) = &self.lab_drop.probe else {
            return;
        };
        let result = match probe.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(INVALID),
        };
        let cancelled = probe.cancel.load(Ordering::Acquire);
        self.lab_drop.probe = None;
        if cancelled {
            return;
        }
        match result {
            Err(reason) => self.lab_feedback(Some(reason)),
            Ok(plan) if !self.same_lab_session(&plan) => self.lab_feedback(Some(CHANGED)),
            Ok(plan) if self.review_counts() != (0, 0) => {
                self.lab_drop.review = Some(plan);
                self.return_from_review_exit = Some(Drawer::Lab);
                self.review_exit_error = None;
                self.open_tool(Drawer::ReviewExit);
            }
            Ok(plan) => self.apply_lab_drop(plan),
        }
    }

    pub(super) fn resume_lab_drop(&mut self) -> bool {
        let Some(plan) = self.lab_drop.review.take() else {
            return false;
        };
        self.return_from_review_exit = None;
        self.review_exit_error = None;
        self.open_tool(Drawer::Lab);
        self.apply_lab_drop(plan);
        true
    }

    fn apply_lab_drop(&mut self, plan: Plan) {
        if !self.same_lab_session(&plan)
            || !plan.a.iter().chain([&plan.b]).all(|clip| {
                clip.mapped
                    || Clip::identify(&clip.path).is_ok_and(|current| {
                        !current.mapped
                            && current.len == clip.len
                            && current.modified == clip.modified
                    })
            })
        {
            self.lab_feedback(Some(CHANGED));
            return;
        }
        self.pause_for_review();
        self.end_compare();
        if let Some(a) = plan.a {
            self.open_lab_primary(a.path);
        }
        self.lab_drop.waiting = Some((self.source_generation, plan.b.path));
        self.lab_feedback(None);
        self.finish_lab_split();
    }

    // The previous B owns its video host until its engine reports Closed.
    // The new A can become ready before or after that happens.
    pub(super) fn finish_lab_split(&mut self) {
        let Some((generation, _)) = self.lab_drop.waiting.as_ref() else {
            return;
        };
        if self.closing
            || self.dead
            || *generation != self.source_generation
            || self.compare.is_some()
        {
            self.lab_drop.waiting = None;
            self.lab_feedback(Some(CHANGED));
            return;
        }
        if self.loading || self.retiring.is_some() {
            return;
        }
        let Some((_, b)) = self.lab_drop.waiting.take() else {
            return;
        };
        if self.loaded && self.info.motion_video() && self.stream.is_none() {
            self.begin_checked_compare(b);
        }
        if self.compare.is_none() {
            self.lab_feedback(Some("Could not start the split. Check both video files."));
        } else {
            self.lab_feedback(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_pair_does_not_sort_or_skip() {
        let pair = [PathBuf::from("z.mp4"), PathBuf::from("a.mp4")];
        assert_eq!(
            lanes(&pair, None),
            Ok((Some(pair[0].as_path()), pair[1].as_path()))
        );
        assert_eq!(
            lanes(&pair[1..], Some(&pair[0])),
            Ok((None, pair[1].as_path()))
        );
        assert_eq!(lanes(&pair[1..], None), Err(NEED_A));
        assert!(lanes(&[], None).is_err());
        assert!(lanes(&[pair[0].clone(), pair[1].clone(), pair[1].clone()], None).is_err());
        assert!(lanes(&[PathBuf::from("Z.MP4")], Some(&pair[0])).is_err());
    }

    #[test]
    fn non_video_and_indirect_paths_never_enter_decoder() {
        for path in [
            "a.mp4",
            r"\\host\video.mp4",
            r"C:\bad.exe",
            r"C:\link.m3u8",
            r"C:\file:stream.mp4",
            "https://host/a.mp4",
        ] {
            assert!(matches!(Clip::identify(Path::new(path)), Err(LOCAL_ONLY)));
        }
    }
}

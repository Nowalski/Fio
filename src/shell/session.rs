//! Session ownership and events. A dropped scan cannot replace a newer queue.
use super::*;
impl App {
    pub(super) fn open_sidecar(&mut self, file: &Path, audio: bool) {
        if !self.loaded || (audio && !self.info.motion_video()) {
            self.notify(if audio {
                "Open a video before adding an audio track."
            } else {
                "Open a video before adding subtitles."
            });
            return;
        }
        if let Some(path) = crate::media::normalize(file)
            && if audio {
                crate::media::is_local_audio(&path)
            } else {
                crate::media::is_local_caption(&path)
            }
            && let Some(path) = path.to_str()
        {
            self.cmd(&[if audio { "audio-add" } else { "sub-add" }, path, "select"]);
            if !audio {
                // Explicitly loading a subtitle should make the new track visible.
                self.set_captions_hidden(false);
            }
        } else {
            self.notify(if audio {
                "Choose an existing local audio file."
            } else {
                "Choose an existing local subtitle file."
            });
        }
    }
    pub(super) fn continue_saved(&mut self) {
        if let Some(path) = self.settings.continue_item().map(|r| r.path.clone()) {
            self.scan_files(vec![path], false, false, true);
        }
    }
    pub(super) fn scan(&mut self, files: Vec<PathBuf>, append: bool, paused: bool) {
        self.scan_files(files, append, paused, false);
    }
    /// The files after the playing one in its folder join the queue.
    pub(super) fn add_following(&mut self) {
        let Some(file) = self.playing_file().map(Path::to_owned) else {
            self.notify("Open a local file first.");
            return;
        };
        if self.job.is_some() {
            self.notify("Fio is still scanning. Add more files after the scan finishes.");
            return;
        }
        let Some(folder) = file.parent().map(Path::to_owned) else {
            return;
        };
        self.scan_files(vec![folder], true, false, false);
        if let Some(job) = &mut self.job {
            job.after = Some(file);
        }
    }
    fn scan_files(&mut self, files: Vec<PathBuf>, append: bool, paused: bool, continue_pick: bool) {
        if files.is_empty() {
            return;
        }
        if files.len() == 1 && core::is_sub(&files[0]) {
            self.open_sidecar(&files[0], false);
            return;
        }
        if self.dead {
            self.notify("Playback engine unavailable. Restart Fio.");
            return;
        }
        if append && self.job.is_some() {
            self.notify("Fio is still scanning. Add more files after the scan finishes.");
            return;
        }
        if !append && !self.scene_can_replace_draft() {
            return;
        }
        if !append && (self.job.is_some() || self.loading || self.loaded) {
            self.initial_b = None;
        }
        // A video dropped with its subtitles: those belong to it.
        let (captions, files): (Vec<_>, Vec<_>) = if append || files.iter().all(|f| core::is_sub(f))
        {
            (Vec::new(), files)
        } else {
            files.into_iter().partition(|f| core::is_sub(f))
        };
        let (tx, rx) = mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.job = Some(Job {
            rx,
            append,
            paused,
            continue_pick,
            after: None,
            captions,
            cancel: cancel.clone(),
        });
        let handle = self.hwnd as usize;
        thread::spawn(move || {
            let result = core::scan(files, &cancel);
            if tx.send(result).is_ok() {
                unsafe {
                    PostMessageW(handle as _, SEARCH_DONE, 0, 0);
                }
            }
        });
        if self.loaded || self.loading {
            self.partial(0, 0, self.w, 56);
        } else {
            self.layout();
        }
    }
    pub(super) fn finished(&mut self) {
        let Some(job) = &self.job else { return };
        let Ok((mut scan, mut bad, reason)) = job.rx.try_recv() else {
            return;
        };
        crate::startup::mark("shell_scan_ready");
        let (append, paused, continue_pick) = (job.append, job.paused, job.continue_pick);
        let after = job.after.clone();
        let captions = job.captions.clone();
        self.job = None;
        if let Some(current) = after {
            // Add following always scans just one folder, never a playlist.
            scan.files = crate::media::following(scan.files, &current);
            // Other files in the folder were not asked for.
            bad = 0;
            if scan.files.is_empty() {
                self.notify("Nothing follows this file in its folder.");
                return;
            }
        }
        if scan.files.is_empty() {
            let reason = if continue_pick {
                "That saved file is unavailable. Open it from its new location."
            } else {
                reason.as_deref().unwrap_or(if bad > 0 {
                    "Missing or unsupported media."
                } else {
                    "No supported media in this folder."
                })
            };
            if !self.loaded {
                self.initial_b = None;
                self.fail = Some(reason.into());
                self.layout();
            }
            self.notify(reason);
            return;
        }
        if append && (self.loaded || self.loading || !self.queue.files.is_empty()) {
            let start = self.queue.files.len();
            self.queue.add_scanned(scan);
            self.refresh_queue(self.queue.current);
            self.layout();
            let added = self.queue.files.len() - start;
            self.notify(match (added, bad) {
                (0, 0) => "Those files are already in the queue.".into(),
                (_, 0) => format!("Added {added} files"),
                _ => format!("Added {added} files. Skipped {bad} unavailable or unsupported."),
            });
            return;
        } else {
            if !self.scene_can_replace_draft() {
                return;
            }
            self.remember();
            unsafe {
                SetWindowTextW(self.ctrl(SEARCH), w!(""));
            }
            self.queue = Queue::default();
            self.queue.add_scanned(scan);
            self.loaded = false;
            self.open_at(0, paused);
            self.captions_next = captions;
            if continue_pick && self.resume_preloaded.is_none() {
                self.notify(
                    "Saved media changed or resume was turned off. Starting at the beginning.",
                );
            }
        }
        if bad > 0 {
            self.notify(format!("Skipped {bad} unavailable or unsupported items"));
        }
    }
    pub(super) fn can_remove_failed_queue_item(&self, i: usize) -> bool {
        self.fail.is_some()
            && !self.loaded
            && !self.loading
            && self.stream.is_none()
            && self.queue.current == Some(i)
    }
    pub(super) fn queue_enter(&mut self) {
        if let Some(i) = self.queue.play_target(self.selected(LIST)) {
            self.open_at(i, false);
        }
    }
    pub(super) fn refresh_queue(&self, select: Option<usize>) {
        unsafe {
            let list = self.ctrl(LIST);
            if list.is_null() {
                return;
            }
            let rows = self.queue.filtered.iter().map(|&idx| {
                let name = title(&self.queue.files[idx]);
                if self.queue.current != Some(idx) {
                    name
                } else if self.fail.is_some() {
                    format!("{name}, unavailable")
                } else {
                    format!("{name}, playing")
                }
            });
            set_rows(list, rows);
            if let Some(row) = select.and_then(|v| self.queue.row(v)) {
                SendMessageW(list, LB_SETCURSEL, row, 0);
            } else {
                SendMessageW(list, LB_SETCURSEL, usize::MAX, 0);
            }
            InvalidateRect(list, null(), 0);
            self.repaint_tool();
        }
    }
    pub(super) fn edit_note(&mut self) {
        if let Some(file) = self.queue.playing() {
            let old = self.journal.draft(Some(file)).is_some();
            self.journal
                .edit_draft(file, self.state.position, text(self.ctrl(ENTRY)));
            if old != self.journal.draft(Some(file)).is_some() {
                self.repaint_tool();
            }
        }
    }
    pub(super) fn refresh_notes(&self) {
        let count = self.journal.get(self.queue.playing()).len();
        unsafe {
            let list = self.ctrl(NOTES);
            if list.is_null() {
                return;
            }
            let rows = self
                .journal
                .get(self.queue.playing())
                .iter()
                .map(|n| format!("{}  {}", stamp(n.at, true), n.text));
            set_rows(list, rows);
            if count == 0 && matches!(GetFocus(), f if f == list || f == self.ctrl(EXPORT)) {
                SetFocus(self.tool.hwnd);
            }
            EnableWindow(self.ctrl(EXPORT), i32::from(count > 0));
            EnableWindow(list, i32::from(count > 0));
            InvalidateRect(list, null(), 0);
        }
        self.footer();
    }
    /// Save where this file is and the preferences now, without closing.
    /// Runs every minute of playback and when Windows ends the session, so
    /// a crash, power cut or shutdown still resumes near the right place.
    /// Preferred languages pick tracks when a file opens (mpv alang/slang).
    /// The audio and subtitle choice and timing on screen now.
    fn track_snapshot(&self) -> crate::track_memory::Tracks {
        use crate::track_memory::Pick;
        let rows = |list: &[crate::engine::Track]| -> (Vec<(i64, String)>, Option<i64>) {
            (
                list.iter().map(|t| (t.id, t.label.clone())).collect(),
                list.iter().find(|t| t.selected).map(|t| t.id),
            )
        };
        let pick = |(rows, id): (Vec<(i64, String)>, Option<i64>)| {
            let rows: Vec<(i64, &str)> = rows.iter().map(|(i, l)| (*i, l.as_str())).collect();
            if rows.is_empty() {
                None
            } else {
                Pick::of(&rows, id)
            }
        };
        crate::track_memory::Tracks {
            audio: pick(rows(&self.info.audio_tracks)).filter(|p| !p.off),
            subtitles: pick(rows(&self.info.subs)),
            audio_delay: self.state.audio_delay,
            sub_delay: self.state.delay,
            sub_speed: crate::track_memory::kept_speed(self.state.sub_speed),
        }
    }
    /// Put back this file's saved tracks and timing, once per open.
    fn restore_tracks(&mut self) {
        let saved = self
            .queue
            .playing()
            .filter(|_| !self.skip_current_history)
            .and_then(|path| self.settings.tracks_for(path, self.source_identity));
        let own = saved.is_some();
        let saved = saved.or_else(|| {
            self.queue
                .playing()
                .filter(|_| !self.skip_current_history)
                .and_then(|path| self.settings.season_tracks(path))
        });
        self.tracks_auto = Some(crate::track_memory::Tracks {
            audio_delay: 0.,
            sub_delay: 0.,
            sub_speed: 0.,
            ..self.track_snapshot()
        });
        let Some(saved) = saved else {
            return;
        };
        let find = |pick: &Option<crate::track_memory::Pick>, list: &[crate::engine::Track]| {
            let rows: Vec<(i64, &str)> = list.iter().map(|t| (t.id, t.label.as_str())).collect();
            pick.as_ref().and_then(|p| p.find(&rows))
        };
        if let Some(Some(id)) = find(&saved.audio, &self.info.audio_tracks) {
            self.set("aid", &id.to_string());
            for t in &mut self.info.audio_tracks {
                t.selected = t.id == id;
            }
        }
        // Shown at once, as the engine will confirm: moving on before it
        // does must not save the file's defaults over these.
        if let Some(pick) = find(&saved.subtitles, &self.info.subs) {
            match pick {
                Some(id) => self.set("sid", &id.to_string()),
                None => self.set("sid", "no"),
            }
            for t in &mut self.info.subs {
                t.selected = Some(t.id) == pick;
            }
        }
        if saved.audio_delay != 0. {
            self.set("audio-delay", &saved.audio_delay.to_string());
            self.state.audio_delay = saved.audio_delay;
        }
        if saved.sub_delay != 0. {
            self.set("sub-delay", &saved.sub_delay.to_string());
            self.state.delay = saved.sub_delay;
        }
        if saved.sub_speed != 0. {
            self.set("sub-speed", &format!("{:.6}", saved.sub_speed));
            self.state.sub_speed = saved.sub_speed;
        }
        // Another episode's picks count as this file's own when it closes.
        if own {
            self.tracks_saved = saved;
        }
    }
    pub(super) fn apply_languages(&self) {
        self.set("alang", self.settings.audio_lang.mpv());
        self.set("slang", self.settings.sub_lang.mpv());
    }
    pub(super) fn checkpoint(&mut self) {
        self.remember();
        if !self.private {
            if self.ready {
                self.settings.volume = self.state.volume.clamp(0., 100.);
            }
            let _ = self.settings.write();
        }
    }
    /// Keep the windowed frame for the next launch: the one saved before
    /// fullscreen, and never the compact audio size.
    fn remember_window(&mut self) {
        // Minimized or maximized, the compact size stays until the restore.
        if self.mini || self.expand_on_restore {
            return;
        }
        let mut now = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as _,
            ..Default::default()
        };
        let place = match self.full {
            Some(saved) => saved,
            None if unsafe { GetWindowPlacement(self.hwnd, &mut now) } != 0 => now,
            None => return,
        };
        let r = place.rcNormalPosition;
        let maximized = place.showCmd == SW_SHOWMAXIMIZED as u32
            || (place.showCmd == SW_SHOWMINIMIZED as u32
                && place.flags & WPF_RESTORETOMAXIMIZED != 0);
        self.settings.window = Some(core::Placement {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            maximized,
        });
    }

    pub(super) fn remember(&mut self) {
        self.remember_window();
        // Every save, including the one before switching files, restarts the
        // minute; a new file's start (before its resume seek) is never saved.
        self.checkpoint_at = Instant::now();
        if let Some(path) = self.queue.playing() {
            if self.loaded && !self.skip_current_history {
                self.settings.remember_loaded(
                    path,
                    self.state.position,
                    self.state.duration,
                    self.source_identity,
                );
                if let Some(auto) = &self.tracks_auto {
                    let keep = self.track_snapshot().changes_from(auto);
                    if keep != self.tracks_saved {
                        let path = path.to_owned();
                        self.settings.remember_tracks(&path, keep.clone());
                        self.tracks_saved = keep;
                    }
                }
            }
            let edit = self.ctrl(ENTRY);
            if !edit.is_null() {
                self.journal
                    .edit_draft(path, self.state.position, text(edit));
            }
        }
    }
    pub(super) fn open_at(&mut self, i: usize, paused: bool) {
        self.open_with_resume(i, paused, true, None);
    }
    pub(super) fn queue_neighbor(&self, direction: isize) -> Option<usize> {
        self.queue.adjacent(direction, self.queue_repeat)
    }
    pub(super) fn move_queue(&mut self, direction: isize) {
        if let Some(step) = self.queue.step(direction, self.queue_repeat) {
            self.open_with_resume(step.index, false, !step.wrapped, Some(step));
        }
    }
    /// Go on to the next file by itself, after passing over `passed`
    /// unplayable ones.
    pub(super) fn advance_queue(&mut self, passed: usize) {
        let before = self.source_generation;
        self.move_queue(1);
        // An unsaved scene edit can keep the current file open.
        if self.source_generation == before {
            return;
        }
        self.advanced = Some(passed);
        match passed {
            0 => {}
            1 => self.notify("Skipped a file that couldn't be played."),
            n => self.notify(format!("Skipped {n} files that couldn't be played.")),
        }
    }
    /// After the queue moved on to a file that can't be played, try the one
    /// after it. Only a few in a row: a whole queue on a drive that was
    /// unplugged should stop and say so.
    fn pass_over(&mut self) -> bool {
        const PASS_OVER: usize = 3;
        let Some(passed) = self.advanced.take() else {
            return false;
        };
        if self.loaded || passed >= PASS_OVER || self.queue_neighbor(1).is_none() {
            return false;
        }
        let before = self.source_generation;
        self.advance_queue(passed + 1);
        self.source_generation != before
    }
    /// A file that failed leaves fullscreen, but a minimized window stays
    /// down: it leaves fullscreen once it is opened again.
    pub(super) fn failed_leaves_fullscreen(&mut self) {
        if self.fail.is_some() && self.full.is_some() && unsafe { IsIconic(self.hwnd) } == 0 {
            self.fullscreen();
        }
    }
    pub(super) fn open_lab_primary(&mut self, path: PathBuf) {
        self.initial_b = None;
        let i = self.queue.ensure_file(path);
        // Pairs always start together, not at a stale resume bookmark.
        self.open_with_resume(i, true, false, None);
    }
    fn open_with_resume(
        &mut self,
        i: usize,
        paused: bool,
        resume: bool,
        step: Option<workspace::QueueStep>,
    ) {
        if i >= self.queue.files.len()
            || self.dead
            || self.closing
            || !self.scene_can_replace_draft()
        {
            return;
        }
        self.remember();
        self.end_compare();
        self.stream = None;
        self.settings.opened();
        self.queue.select(i, step);
        self.refresh_notes();
        let file = self.queue.files[i].clone();
        self.reset_playback();
        // After the reset: a failure of the last file is not this one's.
        self.refresh_queue(Some(i));
        self.skip_current_history = self
            .demo
            .as_ref()
            .is_some_and(|sample| sample.contains(&file));
        let saved = resume
            .then(|| self.settings.resume_candidate(&file))
            .flatten();
        self.resume_preloaded = saved.map(|(at, _)| at);
        self.resume_identity = saved.map(|(_, identity)| identity);
        self.engine.send(Command::Open(
            self.source_generation,
            crate::media::Source::File(file.clone()),
            paused,
            saved,
        ));
        unsafe {
            SetWindowTextW(
                self.hwnd,
                wide(&format!("{}  ·  Fio Player", title(&file))).as_ptr(),
            );
            SetWindowTextW(self.ctrl(TIME), w!(""));
            let draft = self
                .journal
                .draft(Some(&file))
                .map(|draft| draft.text.as_str())
                .unwrap_or_default();
            SetWindowTextW(self.ctrl(ENTRY), wide(draft).as_ptr());
            // An automatic advance must not pull focus out of a field the
            // user is typing in; later letters would become shortcuts.
            if !self.tool_contains(GetFocus()) {
                SetFocus(self.hwnd);
            }
        }
        self.layout();
    }
    fn reset_playback(&mut self) {
        self.seek_target = None;
        self.cancel_intro_scan(false);
        self.suspend_scopes();
        self.preview_cancel(true);
        self.hdr_cancel();
        self.source_generation = self.source_generation.wrapping_add(1);
        self.autosub_forget();
        self.source_identity = None;
        self.set_captions_hidden(false);
        self.fail = None;
        self.advanced = None;
        self.loading = true;
        self.loaded = false;
        // The engine resets both offsets for every file; State notices
        // wait for the load, so don't carry the last file's here.
        self.state.delay = 0.;
        self.state.audio_delay = 0.;
        self.state.sub_speed = 1.;
        self.captions_next.clear();
        self.shape = Default::default();
        self.aspect = Default::default();
        self.sync_aspect();
        self.crop_forget();
        self.cues_forget();
        self.purge_viewing();
        // A timeline drag can reach the end and advance the queue while the
        // button is still down. Release capture, or later clicks never reach
        // the controls.
        if self.drag.take().is_some() {
            unsafe {
                ReleaseCapture();
            }
        }
        // "When this file ends" belongs to the file it was set for.
        if self.sleep.armed() && !self.closing {
            self.sleep_file_changed();
        }
        self.hover = None;
        self.time_view = Default::default();
        self.live_clock = Default::default();
        self.rejoin_pause = None;
        self.state.network = None;
        self.info = Info::default();
        self.picture_sent = Default::default();
        self.picture_problem = None;
        self.mark = (None, None);
        self.state.position = 0.;
        self.state.duration = 0.;
        self.state.eof = false;
        self.queue_finish.clear();
        self.pan = (0., 0.);
        self.resume_preloaded = None;
        self.resume_identity = None;
    }
    pub(super) fn connect_stream(&mut self, retry: bool) {
        if self.dead || self.closing {
            return;
        }
        if retry && let Some(keep_paused) = self.rejoin_pause {
            if !self.loading {
                self.reopen_live(keep_paused);
            }
            return;
        }
        let stream = if retry {
            self.stream.clone()
        } else {
            let value = text(self.ctrl(URL_FIELD));
            match crate::media::StreamUrl::parse(&value) {
                Ok(url) => Some(url),
                Err(problem) => {
                    self.notify(problem);
                    unsafe { SetFocus(self.ctrl(URL_FIELD)) };
                    return;
                }
            }
        };
        if let Some(stream) = stream {
            self.open_stream(stream);
        }
    }
    pub(super) fn open_stream(&mut self, stream: crate::media::StreamUrl) {
        if !self.scene_can_replace_draft() {
            return;
        }
        self.job = None;
        self.initial_b = None;
        self.remember();
        self.end_compare();
        self.queue.clear_current();
        self.refresh_queue(None);
        self.refresh_notes();
        self.stream = Some(stream.clone());
        self.skip_current_history = true;
        self.close_tool(true);
        self.reset_playback();
        self.engine.send(Command::Open(
            self.source_generation,
            crate::media::Source::Stream(stream),
            false,
            None,
        ));
        unsafe {
            SetWindowTextW(self.hwnd, w!("Network stream  ·  Fio Player"));
            SetWindowTextW(self.ctrl(URL_FIELD), w!(""));
            SetWindowTextW(self.ctrl(TIME), w!(""));
            SetWindowTextW(self.ctrl(ENTRY), w!(""));
            SetFocus(self.hwnd);
        }
        self.notify("Connecting to the stream…");
        self.layout();
    }
    pub(super) fn rejoin_live(&mut self) {
        if self.can_rejoin_live() {
            self.reopen_live(self.state.paused);
        }
    }
    fn reopen_live(&mut self, keep_paused: bool) {
        let Some(url) = self.stream.clone() else {
            return;
        };
        // A new load replaces the old byte stream and its local buffering.
        // Keep the current transport's mute/volume and the caller's pause
        // choice. Never seek to mpv's estimated duration.
        self.reset_playback();
        self.rejoin_pause = Some(keep_paused);
        self.engine.send(Command::Open(
            self.source_generation,
            crate::media::Source::Stream(url),
            keep_paused,
            None,
        ));
        self.notify(if keep_paused {
            "Reconnecting. Playback will stay paused."
        } else {
            "Reconnecting to the live stream."
        });
        self.layout();
    }
    pub(super) fn stop_stream(&mut self) {
        if self.stream.take().is_none() {
            return;
        }
        self.engine.send(Command::Stop);
        self.reset_playback();
        self.loading = false;
        if self.full.is_some() {
            self.fullscreen();
        }
        self.sync_mode();
        unsafe {
            SetWindowTextW(self.hwnd, w!("Fio Player"));
        }
        self.notify("Stream stopped.");
        self.layout();
    }
    pub(super) fn begin_compare(&mut self, file: PathBuf) {
        if !crate::media::explicit_file(&file) {
            self.notify("Choose a video for B.");
            return;
        }
        self.begin_checked_compare(file);
    }

    pub(super) fn begin_checked_compare(&mut self, file: PathBuf) {
        if !self.loaded || !self.info.motion_video() || self.stream.is_some() {
            return;
        }
        if self.retiring.is_some() || self.compare.is_some() {
            self.notify("End the current comparison first.");
            return;
        }
        self.cancel_intro_scan(false);
        self.preview_cancel(true);
        self.set("pause", "yes");
        let (w, _, h) = self.view();
        let b = Engine::start(
            self.hwnd as _,
            self.video_b as _,
            (w.max(4) as u32 / 2, h.max(1) as _),
            self.owned,
            true,
            self.effective_hwdec(),
            0.,
        );
        self.compare = Some(Comparison {
            path: file,
            engine: b,
            state: State::default(),
            ready: false,
            loaded: false,
            offset: 0.,
            wipe: false,
            divider: 0.5,
            requested: None,
            last: None,
            outside: false,
            transport: Default::default(),
            seen: Instant::now(),
            sent_speed: 1.,
            audio_selected: false,
        });
        self.sync_picture();
        self.sync_aspect();
        self.layout();
        if self
            .demo
            .as_ref()
            .is_some_and(|sample| self.queue.playing() == Some(sample[0].as_path()))
        {
            self.notify("Demo   ·   Step forward twice. Set B to +40 ms to match.");
        } else {
            self.notify("A/B review   ·   W switches split/wipe   ·   Space plays both");
        }
    }
    pub(super) fn end_compare(&mut self) {
        if let Some(b) = self.compare.take() {
            if b.wipe {
                self.clear_clip();
            }
            b.engine.send(Command::Quit);
            self.retiring = Some(b.engine);
            self.sync_picture();
            self.sync_aspect();
            self.layout();
        }
    }
    fn read_b(&mut self) {
        if let Some(engine) = &self.retiring {
            while let Ok(n) = engine.rx.try_recv() {
                if matches!(n, Notice::Closed) {
                    self.retiring = None;
                    break;
                }
            }
        }
        let Some(b) = &mut self.compare else { return };
        let mut error = None;
        let mut exited = false;
        let mut restarted = false;
        while let Ok(n) = b.engine.rx.try_recv() {
            match n {
                Notice::Ready(_) => {
                    b.ready = true;
                    b.engine.run(&["set", "aid", "no"]);
                    b.engine.send(Command::Open(
                        0,
                        crate::media::Source::File(b.path.clone()),
                        true,
                        None,
                    ));
                    for (k, v) in [
                        ("video-zoom", self.state.zoom),
                        ("video-pan-x", self.pan.0),
                        ("video-pan-y", self.pan.1),
                    ] {
                        b.engine.run(&["set", k, &v.to_string()]);
                    }
                }
                Notice::Loaded(..) => {}
                Notice::Info(i) => {
                    b.audio_selected = i.audio_tracks.iter().any(|track| track.selected);
                    if (i.width == 0 && !i.audio_tracks.is_empty()) || i.cover || i.still {
                        error = Some("Choose a video for B.".into());
                    }
                }
                Notice::State(s) => {
                    b.seen = Instant::now();
                    b.state = s;
                }
                Notice::Restart(s) => {
                    restarted = true;
                    b.seen = Instant::now();
                    b.state = s;
                    if b.loaded {
                        b.last = b.requested.take();
                    } else {
                        b.loaded = true;
                    }
                }
                Notice::Problem(s) | Notice::OpenFailed(_, s) => error = Some(s),
                Notice::Closed => {
                    error = Some("Comparison ended".into());
                    exited = true;
                }
                Notice::Shot(_)
                | Notice::Frame(_)
                | Notice::SubtitleLine(_)
                | Notice::SubtitleStepped(..)
                | Notice::AudioDevices(..)
                | Notice::PictureRejected(_)
                | Notice::LiveDecode(..)
                | Notice::DecodeMode(..)
                | Notice::AudioReconnected(..)
                | Notice::Letterbox(..) => {}
            }
        }
        if let Some(e) = error {
            if exited {
                if self.compare.take().is_some_and(|b| b.wipe) {
                    self.clear_clip();
                }
                self.sync_picture();
                self.sync_aspect();
                self.layout();
            } else {
                self.end_compare();
            }
            self.notify(e);
        } else {
            if restarted {
                self.b_restarted();
            }
            self.align_pair();
        }
    }
    fn update_state(&mut self, s: State) {
        self.a_seen = Instant::now();
        let end = self.loaded
            && !self.info.still
            && self.queue_finish.observe(s.eof, s.paused, s.seeking);
        let change_volume = self.state.volume != s.volume || self.state.muted != s.muted;
        let reconnect_available = self.state.seeking != s.seeking || self.state.eof != s.eof;
        let transport_changed = change_volume
            || self.state.paused != s.paused
            || self.state.eof != s.eof
            || self.state.speed != s.speed;
        let was_live = self.live_timeline();
        self.state = s;
        // The queue reached a video, or it opened slowly, while minimized.
        if self.loaded
            && std::mem::take(&mut self.minimize_check)
            && unsafe { IsIconic(self.hwnd) } != 0
        {
            self.pause_for_minimize();
        }
        let live = self.live_timeline();
        let live_tick = live
            && self.live_clock.observe(
                self.state.position,
                !self.state.paused
                    && !self.state.eof
                    && self.state.network.is_some_and(|n| !n.buffering),
            );
        if (change_volume || reconnect_available) && self.drawer == Drawer::Sound {
            self.layout_tool();
        }
        // An end-of-file sleep timer consumes this end: stay on this file.
        let slept = end && self.sleep_at_end();
        if end
            && !slept
            && self.settings.auto_next
            && !self.repeat
            && self.compare.is_none()
            && self.queue_neighbor(1).is_some()
        {
            self.advance_queue(0);
            return;
        }
        if self.skip_credits() {
            return;
        }
        if self.loaded
            && !self.state.paused
            && self.checkpoint_at.elapsed() >= std::time::Duration::from_secs(60)
            // An open menu lists Recent files by position; don't reorder them
            // under it.
            && !super::popup::tracking()
        {
            self.checkpoint();
        }
        self.update_scene_cue();
        self.maybe_find_intro();
        if self.drawer == Drawer::Transcript {
            self.cue_follow();
        }
        if self.decode.overlay {
            self.sync_decode_view();
        }
        if self.moving {
            return;
        }
        // Live controls don't use the engine's growing estimated duration.
        // Repaint only when the visible second or a real control changes.
        if live != was_live {
            // Seekability first arrives in the engine's state, after Info
            // has placed the source title. Place or remove the Live action.
            self.layout();
        } else if !live || live_tick || transport_changed {
            let key = self.transport_key();
            if live || transport_changed || key != self.painted_transport {
                self.painted_transport = key;
                self.sync_labels();
                self.footer();
            }
        }
        if matches!(self.drawer, Drawer::Lab | Drawer::Doctor) {
            self.refresh_live_tool();
        }
    }
    pub(super) fn pump(&mut self) {
        while let Ok(n) = self.engine.rx.try_recv() {
            if self.closing && !matches!(n, Notice::Closed) {
                continue;
            }
            match n {
                Notice::Ready(_) => {
                    self.ready = true;
                    self.apply_languages();
                    // Launch already asked for the chosen output, and said so
                    // if it is missing; this only lists what is there.
                    self.engine.send(Command::AudioDevice(None));
                    if self.settings.captions != core::Captions::default() {
                        self.send_captions();
                    }
                    self.layout();
                }
                Notice::Loaded(generation, source, identity) => {
                    if generation != self.source_generation {
                        continue;
                    }
                    match source {
                        crate::media::Source::File(file)
                            if self.stream.is_none()
                                && self.queue.playing() == Some(file.as_path()) => {}
                        crate::media::Source::Stream(stream)
                            if self.stream.as_ref() == Some(&stream) =>
                        {
                            self.notify(match self.rejoin_pause {
                                Some(true) => "Rejoined the stream. Still paused.",
                                Some(false) => "Rejoined the live stream.",
                                None => "Playing network media.",
                            });
                        }
                        _ => continue,
                    }
                    self.source_identity = identity;
                    self.tracks_pending = self.stream.is_none();
                    self.minimize_check = true;
                    self.advanced = None;
                    self.tracks_auto = None;
                    self.tracks_saved = Default::default();
                    // The worker skipped a saved time recorded for other bytes.
                    if let Some(saved) = self.resume_identity.take()
                        && !identity.is_some_and(|now| now.resumes(&saved))
                        && self.resume_preloaded.take().is_some()
                    {
                        self.notify(
                            "This file changed since it was saved. Starting at the beginning.",
                        );
                    }
                    self.loaded = true;
                    self.fail = None;
                    // Keep the warming video host mounted until its first
                    // metadata arrives; an empty Info must not hide it.
                }
                Notice::Info(info) => {
                    if self.loaded {
                        let relayout = self.loading
                            || self.info.width != info.width
                            || self.info.height != info.height
                            || self.info.still != info.still
                            || self.info.cover != info.cover
                            || self.info.music_title != info.music_title;
                        self.loading = false;
                        self.rejoin_pause = None;
                        self.info = *info;
                        if std::mem::take(&mut self.tracks_pending) {
                            self.restore_tracks();
                            // After the file's own saved tracks: these were
                            // picked now.
                            for file in std::mem::take(&mut self.captions_next) {
                                self.open_sidecar(&file, false);
                            }
                        }
                        self.sync_picture();
                        self.crop_sync();
                        if matches!(self.drawer, Drawer::Picture | Drawer::Sound | Drawer::Crop) {
                            self.layout_tool();
                        }
                        if self.drawer == Drawer::Transcript {
                            // A loaded or newly selected subtitle file.
                            self.cue_sync_source();
                        }
                        self.sync_mode();
                        if self.info.motion_video() {
                            if let Some(file) = self.initial_b.take() {
                                self.begin_compare(file);
                            }
                        } else if (self.info.still || self.info.audio_only())
                            && self.initial_b.take().is_some()
                        {
                            self.notify("Open a local video to compare cuts.");
                        }
                        if relayout {
                            self.layout();
                        } else {
                            // Chapter marks may have changed.
                            self.footer();
                            if self.drawer == Drawer::Doctor {
                                self.repaint_tool();
                            }
                        }
                    }
                }
                signal @ (Notice::State(_) | Notice::Restart(_)) => {
                    let s = match signal {
                        Notice::Restart(s) => {
                            self.pair_a_restarted(&s);
                            // The seek being waited for has landed.
                            if self
                                .seek_target
                                .is_some_and(|(t, _)| (s.position - t).abs() < 1.)
                            {
                                self.seek_target = None;
                            }
                            s
                        }
                        Notice::State(s) => s,
                        _ => unreachable!(),
                    };
                    if !self.loading {
                        self.update_state(s);
                        if self.loaded
                            && self.state.duration > 0.
                            && let Some(t) = self.resume_preloaded.take()
                        {
                            self.notify(format!(
                                "Resumed at {}   ·   Home starts over",
                                stamp(t, false)
                            ));
                        }
                    }
                }
                Notice::LiveDecode(tag, samples) => self.receive_decode(tag, samples),
                Notice::Letterbox(tag, measured) => self.crop_measured(tag, measured),
                Notice::DecodeMode(tag, hardware, ok) => self.decode_mode_result(tag, hardware, ok),
                Notice::AudioReconnected(tag, result) => {
                    if self.audio_reconnect == Some(tag) {
                        self.audio_reconnect = None;
                    }
                    if tag == self.source_generation && self.loaded {
                        self.notify(result.message());
                        if self.drawer == Drawer::Sound {
                            self.layout_tool();
                        }
                    }
                }
                Notice::PictureRejected(problem) => {
                    self.picture = Default::default();
                    self.picture_sent = Default::default();
                    self.picture_problem = Some(problem);
                    if self.drawer == Drawer::Picture {
                        self.layout_tool();
                    } else {
                        self.notify(problem);
                    }
                }
                Notice::Shot(dest) => {
                    self.notify(format!("Saved to Fio Exports  ·  {}", title(&dest)))
                }
                Notice::AudioDevices(list, now, missing) => {
                    self.audio_devices = list;
                    self.audio_device = now;
                    if matches!(
                        self.drawer,
                        Drawer::Sound | Drawer::Advanced | Drawer::Preferences
                    ) {
                        self.layout_tool();
                    }
                    if missing {
                        self.notify(
                            "Your chosen sound output isn't connected. Playing through the system default.",
                        );
                    } else if self.ready
                        && !self.settings.audio_device.is_empty()
                        && self.audio_device != self.settings.audio_device
                        && self
                            .audio_devices
                            .iter()
                            .any(|(n, _)| *n == self.settings.audio_device)
                    {
                        // The chosen output came back (plugged in, switched on).
                        self.engine.send(Command::AudioDevice(Some(
                            self.settings.audio_device.clone(),
                        )));
                    }
                }
                Notice::Frame(frame) => self.notify(
                    match frame.and_then(|(w, h, px)| unsafe { copy_frame(self.hwnd, w, h, px) }) {
                        Ok(()) => "Frame copied".into(),
                        Err(e) => e,
                    },
                ),
                Notice::SubtitleLine(line) => {
                    let line = line.trim();
                    self.notify(if line.is_empty() {
                        "No subtitle text on screen right now.".into()
                    } else {
                        match unsafe { copy_text(self.hwnd, line) } {
                            Ok(()) => "Subtitle line copied".to_owned(),
                            Err(e) => e,
                        }
                    });
                }
                Notice::SubtitleStepped(next, moved) => self.notify(match (moved, next) {
                    (true, true) => "Subtitles moved to the next line",
                    (true, false) => "Subtitles moved to the previous line",
                    (false, true) => "No later subtitle line",
                    (false, false) => "No earlier subtitle line",
                }),
                Notice::OpenFailed(generation, _) if generation != self.source_generation => {}
                notice @ (Notice::Problem(_) | Notice::OpenFailed(_, _)) => {
                    let open_failed = matches!(notice, Notice::OpenFailed(_, _));
                    let e = match notice {
                        Notice::Problem(e) | Notice::OpenFailed(_, e) => e,
                        _ => unreachable!(),
                    };
                    if open_failed && self.pass_over() {
                        continue;
                    }
                    // While a file opens, a plain problem comes from an
                    // earlier command; the open reports its own failure.
                    if open_failed || !self.ready {
                        // Lost mid-playback (drive or output gone): keep the
                        // place for Retry, and stop B with it.
                        if self.loaded {
                            self.remember();
                        }
                        self.end_compare();
                        self.initial_b = None;
                        self.fail = Some(if self.stream.is_some() {
                            "Stream unavailable. Check the address and connection, then try again."
                                .into()
                        } else {
                            e
                        });
                        self.loaded = false;
                        self.loading = false;
                        self.failed_leaves_fullscreen();
                        if matches!(self.drawer, Drawer::Lab | Drawer::Doctor) {
                            self.close_tool(false);
                        }
                        self.sync_mode();
                        // Screen readers read the row's state from its text.
                        self.refresh_queue(self.queue.selected(self.selected(LIST)));
                        self.layout();
                    } else {
                        self.notify(e);
                    }
                }
                Notice::Closed => {
                    if !self.closing {
                        if self.loaded {
                            self.remember();
                        }
                        self.end_compare();
                    }
                    self.dead = true;
                    self.loaded = false;
                    self.loading = false;
                    if !self.closing {
                        self.layout();
                    }
                }
            }
        }
        self.read_b();
        self.finish_lab_split();
        self.sync_windows_transport();
        if self.closing && self.dead && self.retiring.is_none() {
            unsafe {
                PostQuitMessage(0);
            }
        }
    }
    pub(super) fn close(&mut self) {
        self.close_tool(false);
        if self.closing {
            return;
        }
        self.closing = true;
        self.cancel_intro_scan(false);
        if let Some(progress) = &self.update_progress {
            progress
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.preview_shutdown();
        self.native_transport.stop();
        self.job = None;
        self.remember();
        if !self.private {
            if self.ready {
                self.settings.volume = self.state.volume.clamp(0., 100.);
            }
            if self.settings.write().is_err() {
                self.notify("Couldn't save preferences");
            }
        }
        self.end_compare();
        self.engine.send(Command::Quit);
        unsafe {
            SetTimer(self.hwnd, TIMER_CLOSE, 7000, None);
            ShowWindow(self.hwnd, SW_HIDE);
        }
        if self.dead && self.retiring.is_none() {
            unsafe {
                PostQuitMessage(0);
            }
        }
    }
}
/// Puts BGR0 rows on the clipboard as a 32-bit bottom-up DIB, which Paint,
/// Office, browsers and chat apps all accept.
unsafe fn copy_frame(owner: HWND, w: usize, h: usize, mut px: Vec<u8>) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    const CF_DIB: u32 = 8;
    let failed = || "Couldn't copy the frame".to_string();
    let row = w * 4;
    if w == 0 || h == 0 || px.len() != row * h || i32::try_from(w).is_err() {
        return Err(failed());
    }
    // Some programs read the fourth byte as alpha.
    for p in px.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: u32::try_from(px.len()).map_err(|_| failed())?,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    unsafe {
        let size = size_of::<BITMAPINFOHEADER>() + px.len();
        let mem = GlobalAlloc(GMEM_MOVEABLE, size);
        if mem.is_null() {
            return Err(failed());
        }
        let dst = GlobalLock(mem).cast::<u8>();
        if dst.is_null() {
            GlobalFree(mem);
            return Err(failed());
        }
        std::ptr::copy_nonoverlapping(
            (&raw const header).cast::<u8>(),
            dst,
            size_of::<BITMAPINFOHEADER>(),
        );
        let pixels = dst.add(size_of::<BITMAPINFOHEADER>());
        // A positive height means the last row comes first.
        for (y, line) in px.chunks_exact(row).rev().enumerate() {
            std::ptr::copy_nonoverlapping(line.as_ptr(), pixels.add(y * row), row);
        }
        GlobalUnlock(mem);
        if !open_clipboard(owner) {
            GlobalFree(mem);
            return Err("The clipboard is busy. Try again.".into());
        }
        EmptyClipboard();
        let placed = !SetClipboardData(CF_DIB, mem).is_null();
        CloseClipboard();
        if !placed {
            GlobalFree(mem);
            return Err(failed());
        }
    }
    Ok(())
}
/// Clipboard managers hold it for a moment after each copy, so wait briefly.
unsafe fn open_clipboard(owner: HWND) -> bool {
    use windows_sys::Win32::System::DataExchange::OpenClipboard;
    for wait in [0, 10, 10, 20, 20] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        if unsafe { OpenClipboard(owner) } != 0 {
            return true;
        }
    }
    false
}
/// What Ctrl+V can open.
pub(super) enum Pasted {
    Files(Vec<PathBuf>),
    Text(String),
}
/// Copied files, or a copied path or web address.
pub(super) unsafe fn pasted(owner: HWND) -> Option<Pasted> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::UI::Shell::DragQueryFileW;
    const CF_UNICODETEXT: u32 = 13;
    const CF_HDROP: u32 = 15;
    unsafe {
        if !open_clipboard(owner) {
            return None;
        }
        let drop = GetClipboardData(CF_HDROP);
        let found = if !drop.is_null() {
            let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0).min(20_000);
            let files = (0..count)
                .filter_map(|i| {
                    let len = DragQueryFileW(drop, i, null_mut(), 0);
                    let mut name = vec![0u16; len as usize + 1];
                    let got = DragQueryFileW(drop, i, name.as_mut_ptr(), len + 1);
                    use std::os::windows::ffi::OsStringExt;
                    (got > 0).then(|| std::ffi::OsString::from_wide(&name[..got as usize]).into())
                })
                .collect::<Vec<PathBuf>>();
            (!files.is_empty()).then_some(Pasted::Files(files))
        } else {
            let mem = GetClipboardData(CF_UNICODETEXT);
            let text = if mem.is_null() {
                null_mut()
            } else {
                GlobalLock(mem).cast::<u16>()
            };
            if text.is_null() {
                None
            } else {
                // A path or address is short; never read past the block.
                let room = (GlobalSize(mem) / 2).min(8192);
                let units = std::slice::from_raw_parts(text, room);
                let end = units.iter().position(|&c| c == 0).unwrap_or(room);
                let line = String::from_utf16_lossy(&units[..end]);
                GlobalUnlock(mem);
                // Explorer's "Copy as path" adds quotes.
                let line = line.trim().trim_matches('"').trim();
                (!line.is_empty()).then(|| Pasted::Text(line.to_owned()))
            }
        };
        CloseClipboard();
        found
    }
}
/// Puts plain text on the clipboard, with Windows line ends.
pub(super) unsafe fn copy_text(owner: HWND, text: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    const CF_UNICODETEXT: u32 = 13;
    let failed = || "Couldn't copy the text".to_string();
    let text = crate::chrome::wide(&text.lines().collect::<Vec<_>>().join("\r\n"));
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()));
        if mem.is_null() {
            return Err(failed());
        }
        let dst = GlobalLock(mem).cast::<u16>();
        if dst.is_null() {
            GlobalFree(mem);
            return Err(failed());
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), dst, text.len());
        GlobalUnlock(mem);
        if !open_clipboard(owner) {
            GlobalFree(mem);
            return Err("The clipboard is busy. Try again.".into());
        }
        EmptyClipboard();
        let placed = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
        CloseClipboard();
        if !placed {
            GlobalFree(mem);
            return Err(failed());
        }
    }
    Ok(())
}
/// Replaces an owner-drawn list's row texts, keeping its scroll position.
unsafe fn set_rows(list: HWND, rows: impl Iterator<Item = String>) {
    unsafe {
        let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0);
        let picked = SendMessageW(list, LB_GETCURSEL, 0, 0);
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for row in rows {
            let text = crate::chrome::wide(&row);
            SendMessageW(list, LB_ADDSTRING, 0, text.as_ptr() as isize);
        }
        if picked >= 0 {
            SendMessageW(list, LB_SETCURSEL, picked as usize, 0);
        }
        if top > 0 {
            SendMessageW(list, LB_SETTOPINDEX, top as usize, 0);
        }
        SendMessageW(list, WM_SETREDRAW, 1, 0);
    }
}

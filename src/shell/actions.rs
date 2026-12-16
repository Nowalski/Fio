//! One action map, shared by the mouse, shortcuts and native menus.
use super::*;
type MenuItem = popup::Item;
fn normal(id: usize, name: &str) -> MenuItem {
    (id, name.into(), true, false)
}
fn separator() -> MenuItem {
    (0, String::new(), false, false)
}
impl App {
    pub(super) fn menu(&self, id: usize) -> Vec<MenuItem> {
        let enabled = |id, name: &str| (id, name.into(), self.loaded, false);
        let toggle = |id, name: &str, checked| (id, name.into(), true, checked);
        match id {
            CONTEXT_MENU => vec![
                enabled(
                    PLAY,
                    if self.state.eof {
                        "Replay from start\tSpace"
                    } else if self.state.paused {
                        "Play\tSpace"
                    } else {
                        "Pause\tSpace"
                    },
                ),
                (
                    LOOP,
                    "Repeat file\tR".into(),
                    self.loaded && !self.info.still,
                    self.repeat,
                ),
                (
                    GO_START,
                    "Go to beginning\tHome".into(),
                    self.timeline_enabled(),
                    false,
                ),
                separator(),
                (
                    PICTURE_WINDOW,
                    "Picture and LUT…\tP".into(),
                    self.info.motion_video(),
                    false,
                ),
                (
                    ASPECT_MENU,
                    "Aspect ratio  ›".into(),
                    self.available_aspect(),
                    false,
                ),
                (
                    PLAYBACK_MENU,
                    "Playback options  >".into(),
                    self.loaded,
                    false,
                ),
                (
                    CHAPTERS,
                    "Chapters  ›\tCtrl+J".into(),
                    self.timeline_enabled() && !self.info.chapters.is_empty(),
                    false,
                ),
                (
                    BOOKMARKS_MENU,
                    "Bookmarks  ›\tCtrl+K".into(),
                    self.local_viewing() && !self.private,
                    false,
                ),
                (
                    SCENE_MENU,
                    "Scene markers  ›".into(),
                    self.local_viewing(),
                    false,
                ),
                enabled(AUDIO, "Audio tracks  ›\tA"),
                (
                    SUB,
                    "Subtitles  ›\tS".into(),
                    self.loaded && self.info.motion_video(),
                    false,
                ),
                (
                    FULL,
                    if self.full.is_some() {
                        "Exit fullscreen\tEsc".into()
                    } else {
                        "Fullscreen\tF".into()
                    },
                    self.loaded && !self.mini,
                    false,
                ),
                normal(QUEUE, "Play queue\tQ"),
                separator(),
                normal(OPEN, "Open media…\tCtrl+O"),
                normal(OPEN_STREAM, "Open network stream…\tCtrl+U"),
                normal(PREFERENCES, "Preferences\tCtrl+,"),
                normal(MORE, "All commands\tAlt+M"),
            ],
            SPEED => SPEEDS
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    (
                        RATE + i,
                        format!("{x}×"),
                        true,
                        (*x - self.state.speed).abs() < 0.001,
                    )
                })
                .collect(),
            AUDIO => {
                let mut items = vec![
                    normal(SOUND_WINDOW, "Sound and volume\tV"),
                    enabled(
                        VOL,
                        if self.state.muted {
                            "Unmute\tM"
                        } else {
                            "Mute\tM"
                        },
                    ),
                    separator(),
                ];
                for (i, t) in self.info.audio_tracks.iter().enumerate() {
                    items.push((AUD + i, t.label.clone(), true, t.selected));
                }
                if self.info.audio_tracks.is_empty() {
                    items.push((0, "No audio track".into(), false, false));
                }
                if self.info.motion_video() {
                    items.extend([
                        separator(),
                        normal(ADD_AUDIO, "Add an audio file…"),
                        normal(AUDIO_SYNC_MENU, "Audio synchronization"),
                    ]);
                }
                items
            }
            AUDIO_SYNC_MENU => vec![
                (
                    0,
                    format!("Audio offset   {:+.0} ms", self.state.audio_delay * 1000.),
                    false,
                    false,
                ),
                separator(),
                normal(AUDIO_EARLY, "Move audio earlier by 50 ms"),
                normal(AUDIO_LATE, "Move audio later by 50 ms"),
                (
                    AUDIO_SYNC_RESET,
                    "Reset audio offset".into(),
                    self.state.audio_delay.abs() > 0.0001,
                    false,
                ),
            ],
            SUB => {
                let mut items = vec![
                    enabled(ADD_CAPTION, "Load subtitles…"),
                    separator(),
                    toggle(SUB_OFF, "Off", !self.info.subs.iter().any(|s| s.selected)),
                ];
                for (i, t) in self.info.subs.iter().enumerate() {
                    items.push((CAP + i, t.label.clone(), !t.secondary, t.selected));
                }
                items.extend([
                    separator(),
                    normal(CAPTIONS_WINDOW, "Appearance: size and position…"),
                    enabled(CAPTION_TUNING, "Subtitle timing"),
                    enabled(DUAL_MENU, "Second subtitle (top)"),
                ]);
                items
            }
            CAPTION_TUNING => vec![
                (
                    0,
                    format!("Current delay   {:+.2} s", self.state.delay),
                    false,
                    false,
                ),
                separator(),
                normal(DELAY_DOWN, "Earlier by 100 ms"),
                normal(DELAY_UP, "Later by 100 ms"),
                (
                    CAPTION_DELAY_RESET,
                    "Reset subtitle delay".into(),
                    self.state.delay.abs() > 0.0001,
                    false,
                ),
            ],
            DUAL_MENU => {
                let mut items = vec![toggle(
                    DUAL_OFF,
                    "Off",
                    !self.info.subs.iter().any(|s| s.secondary),
                )];
                for (i, t) in self
                    .info
                    .subs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.text_subtitle)
                {
                    let label = if t.selected {
                        format!("{} (primary)", t.label)
                    } else {
                        t.label.clone()
                    };
                    items.push((DUAL_TRACK + i, label, !t.selected, t.secondary));
                }
                if !self
                    .info
                    .subs
                    .iter()
                    .any(|t| t.text_subtitle && !t.selected)
                {
                    items.push((0, "Load another text track first".into(), false, false));
                }
                items.extend([
                    separator(),
                    (
                        0,
                        format!("Top delay  {:+.2} s", self.state.secondary_delay),
                        false,
                        false,
                    ),
                    normal(DUAL_EARLY, "Earlier by 100 ms"),
                    normal(DUAL_LATE, "Later by 100 ms"),
                    (
                        TOP_DELAY_RESET,
                        "Reset top subtitle delay".into(),
                        self.state.secondary_delay.abs() > 0.0001,
                        false,
                    ),
                ]);
                items
            }
            ASPECT_MENU => {
                use presentation::Shape::*;
                let enabled = self.available_aspect();
                let mut result = [
                    (ASPECT_ORIGINAL, Original),
                    (ASPECT_CLASSIC, Classic),
                    (ASPECT_WIDE, Wide),
                    (ASPECT_SCOPE, Scope),
                    (ASPECT_SQUARE, Square),
                ]
                .into_iter()
                .map(|(id, shape)| {
                    (
                        id,
                        shape.label().into(),
                        enabled,
                        self.aspect == shape && self.effective_shape() == Original,
                    )
                })
                .collect::<Vec<_>>();
                result.extend([
                    separator(),
                    (
                        FRAME_WINDOW,
                        "Matte framing…\tX".into(),
                        enabled,
                        self.effective_shape() != Original,
                    ),
                ]);
                result
            }
            CHAPTERS => {
                if self.info.chapters.is_empty() || !self.timeline_enabled() {
                    vec![(0, "No embedded chapters in this media".into(), false, false)]
                } else {
                    let current = self
                        .info
                        .chapters
                        .partition_point(|(at, _)| *at <= self.state.position + 0.005)
                        .checked_sub(1);
                    self.info
                        .chapters
                        .iter()
                        .enumerate()
                        .map(|(i, (t, label))| {
                            (
                                CHAP + i,
                                format!("{}   {label}", stamp(*t, false)),
                                *t < self.state.duration,
                                current == Some(i),
                            )
                        })
                        .collect()
                }
            }
            BOOKMARKS_MENU | BOOKMARK_REMOVE_MENU => {
                let remove = id == BOOKMARK_REMOVE_MENU;
                let ok = self.local_viewing() && !self.private;
                let mut items = Vec::new();
                if !remove {
                    items.push((BOOKMARK_ADD, "Save current time\tCtrl+B".into(), ok, false));
                    if ok && !self.bookmarks().is_empty() {
                        items.push(separator());
                    }
                }
                if ok {
                    for (i, mark) in self.bookmarks().iter().enumerate() {
                        items.push((
                            if remove {
                                BOOKMARK_REMOVE + i
                            } else {
                                BOOKMARK_JUMP + i
                            },
                            mark.label.clone(),
                            mark.at() < self.state.duration,
                            false,
                        ));
                    }
                }
                if self.bookmarks().is_empty() {
                    items.push((
                        0,
                        if self.private {
                            "Private playback does not read bookmarks"
                        } else if !ok {
                            "Open a local video to use bookmarks"
                        } else {
                            "No bookmarks saved for this video"
                        }
                        .into(),
                        false,
                        false,
                    ));
                } else if !remove {
                    items.extend([
                        separator(),
                        normal(BOOKMARK_REMOVE_MENU, "Remove a bookmark  ›"),
                    ]);
                }
                items
            }
            SCENE_MENU => {
                use crate::viewing::Warnings;
                let ok = self.local_viewing();
                let loaded = ok && self.has_scene_ranges();
                vec![
                    (
                        SCENE_IMPORT,
                        "Import local scene markers…".into(),
                        ok,
                        false,
                    ),
                    (SCENE_UNLOAD, "Unload scene markers".into(), loaded, false),
                    separator(),
                    (
                        SCENE_OFF,
                        "Warnings off".into(),
                        loaded,
                        self.warning_mode() == Warnings::Off,
                    ),
                    (
                        SCENE_ASK,
                        "Warn and let me skip".into(),
                        loaded,
                        self.warning_mode() == Warnings::Ask,
                    ),
                    (
                        SCENE_AUTO,
                        "Skip marked scenes automatically".into(),
                        loaded,
                        self.warning_mode() == Warnings::Skip,
                    ),
                    separator(),
                    (
                        0,
                        "Imported ranges only. Unmarked scenes are not checked.".into(),
                        false,
                        false,
                    ),
                ]
            }
            RECENT => {
                let mut items = self
                    .settings
                    .recent
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let name = title(&r.path);
                        let label = if self.settings.resume
                            && r.identity.is_some()
                            && core::safe_resume(r.pos, r.length).is_some()
                        {
                            format!("{name}\t{}", stamp(r.pos, false))
                        } else {
                            name
                        };
                        (FILES + i, label, true, false)
                    })
                    .collect::<Vec<_>>();
                items.extend([separator(), normal(CLEAR, "Clear history")]);
                items
            }
            MEDIA_MENU => vec![
                normal(OPEN_FOLDER, "Open folder…\tCtrl+Shift+O"),
                normal(ADD, "Add to queue…\tCtrl+L"),
                normal(LOAD_QUEUE, "Open saved queue…"),
                (
                    SAVE_QUEUE,
                    "Save queue with full paths".into(),
                    !self.queue.files.is_empty(),
                    false,
                ),
                (
                    RECENT,
                    "Recent files  ›".into(),
                    !self.settings.recent.is_empty(),
                    false,
                ),
                (
                    DEMO,
                    "Try the Frame Lab demo".into(),
                    self.show_demo(),
                    false,
                ),
                normal(EXPORT_FOLDER, "Open export folder"),
            ],
            PLAYBACK_MENU => vec![
                (
                    CHAPTERS,
                    "Chapters  ›\tCtrl+J".into(),
                    self.timeline_enabled() && !self.info.chapters.is_empty(),
                    false,
                ),
                (
                    BOOKMARKS_MENU,
                    "Bookmarks  ›\tCtrl+K".into(),
                    self.local_viewing() && !self.private,
                    false,
                ),
                (
                    SCENE_MENU,
                    "Scene markers  ›".into(),
                    self.local_viewing(),
                    false,
                ),
                enabled(AUDIO, "Audio tracks  ›\tA"),
                (
                    SUB,
                    "Subtitles  ›\tS".into(),
                    self.info.motion_video(),
                    false,
                ),
                (
                    SPEED,
                    "Playback speed  ›".into(),
                    self.loaded && !self.info.still,
                    false,
                ),
                separator(),
                (
                    ASPECT_MENU,
                    "Aspect ratio  ›".into(),
                    self.available_aspect(),
                    false,
                ),
                (
                    ROTATE,
                    "Rotate picture clockwise".into(),
                    self.info.width > 0 && self.compare.is_none(),
                    false,
                ),
                (
                    RESET_ROTATION,
                    "Reset picture rotation".into(),
                    self.info.width > 0 && self.state.rotation != 0 && self.compare.is_none(),
                    false,
                ),
                (
                    DEINTERLACE,
                    "Deinterlace picture".into(),
                    self.info.motion_video() && self.compare.is_none(),
                    self.state.deinterlace,
                ),
                (
                    LOOP,
                    "Repeat file\tR".into(),
                    self.loaded && !self.info.still,
                    self.repeat,
                ),
                normal(QUEUE_ORDER_MENU, "Queue and playback order  >"),
                enabled(MARK_A, "Set loop start here"),
                (MARK_B, "Loop to here".into(), self.mark.0.is_some(), false),
                (
                    REMOVE_LOOP,
                    "Clear range".into(),
                    self.mark.0.is_some(),
                    false,
                ),
            ],
            QUEUE_ORDER_MENU => vec![
                normal(QUEUE, "Open play queue\tQ"),
                separator(),
                toggle(AUTONEXT, "Play next automatically", self.settings.auto_next),
                (
                    QUEUE_SHUFFLE,
                    "Shuffle queue".into(),
                    self.queue.files.len() > 1,
                    self.queue.shuffled(),
                ),
                (
                    QUEUE_REPEAT,
                    "Repeat queue".into(),
                    self.queue.files.len() > 1,
                    self.queue_repeat,
                ),
            ],
            REVIEW_MENU => vec![
                (
                    LAB,
                    "Frame Lab\tL".into(),
                    self.loaded && self.stream.is_none(),
                    false,
                ),
                (
                    if self.compare.is_some() {
                        STOP_COMPARE
                    } else {
                        COMPARE
                    },
                    if self.compare.is_some() {
                        "End comparison"
                    } else {
                        "Compare files…\tB"
                    }
                    .into(),
                    self.loaded && self.info.motion_video() && self.stream.is_none(),
                    false,
                ),
                (
                    SCREENSHOT,
                    "Save video frame\tCtrl+S".into(),
                    self.loaded && self.info.width > 0,
                    false,
                ),
                (
                    EXPORT_REVIEW,
                    "Export all notes + filenames (JSON)".into(),
                    self.journal.notes.values().any(|n| !n.is_empty()),
                    false,
                ),
                enabled(DETAILS, "Playback Doctor\tI"),
            ],
            MORE => {
                let mut items = vec![
                    normal(OPEN, "Open media…\tCtrl+O"),
                    normal(OPEN_STREAM, "Open network stream…\tCtrl+U"),
                    (
                        STOP_STREAM,
                        "Stop network stream".into(),
                        self.stream.is_some(),
                        false,
                    ),
                    normal(MEDIA_MENU, "Folders, queues and recent files  ›"),
                    normal(PLAYBACK_MENU, "Playback options  ›"),
                    separator(),
                    normal(REVIEW_MENU, "Review and snapshots  >"),
                    separator(),
                    normal(PREFERENCES, "Preferences\tCtrl+,"),
                    (
                        CHECK_UPDATES,
                        "Check for updates…".into(),
                        self.update_task.is_none(),
                        false,
                    ),
                    normal(PICTURE_WINDOW, "Picture and viewing look\tP"),
                    normal(SOUND_WINDOW, "Sound and volume\tV"),
                    normal(HELP_CENTER, "Help and about"),
                    normal(QUIT, "Exit\tAlt+F4"),
                ];
                if self.live_timeline() || self.rejoining_live() {
                    items.insert(
                        2,
                        (
                            REJOIN_LIVE,
                            "Rejoin live".into(),
                            self.can_rejoin_live(),
                            false,
                        ),
                    );
                }
                items
            }
            _ => Vec::new(),
        }
    }
    pub(super) fn popup(&self, id: usize) {
        unsafe {
            PostMessageW(self.hwnd, POPUP, id, -1);
        }
    }
    pub(super) fn fullscreen(&mut self) {
        self.preview_forget_window();
        if self.mini {
            return;
        }
        unsafe {
            if self.full.is_some() {
                self.hud_hide();
            }
            if let Some(original) = self.full.take() {
                SetWindowLongPtrW(
                    self.hwnd,
                    GWL_STYLE,
                    (WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_VISIBLE) as isize,
                );
                SetWindowPlacement(self.hwnd, &original);
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            } else if self.loaded {
                let mut original = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as _,
                    ..Default::default()
                };
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as _,
                    ..Default::default()
                };
                if GetWindowPlacement(self.hwnd, &mut original) == 0
                    || GetMonitorInfoW(monitor, &mut info) == 0
                {
                    return;
                }
                self.full = Some(original);
                let r = info.rcMonitor;
                SetWindowLongPtrW(
                    self.hwnd,
                    GWL_STYLE,
                    (WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN) as _,
                );
                SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED,
                );
            }
            SetFocus(self.hwnd);
            self.layout();
            self.hud_reveal(false);
        }
    }
    pub(super) fn seek(&mut self, to: f64) {
        if self.loaded
            && to.is_finite()
            && let Some(span) = self.seek_span()
        {
            let max = (span - 0.001).max(0.);
            let target = self.protect_seek(to.clamp(0., max)).clamp(0., max);
            self.stage_pair_seek(target);
            self.engine.send(Command::Seek(target));
        }
    }
    pub(super) fn volume_to(&mut self, n: f64) {
        let n = n.round().clamp(0., self.volume_ceiling());
        if n > presentation::NORMAL_CEILING && !self.boost_warned {
            self.boost_warned = true;
            self.notify("Over 100% can be loud or clip.");
        }
        if self.state.muted && n > 0. {
            self.set("mute", "no");
        }
        self.set("volume", &n.to_string());
        self.state.volume = n;
        self.sync_labels();
        self.footer();
        if self.drawer == Drawer::Sound {
            self.layout_tool();
        }
    }
    fn paired(&self, k: &str, val: f64) {
        let v = val.to_string();
        self.set(k, &v);
        if let Some(b) = &self.compare {
            b.engine.run(&["set", k, &v]);
        }
    }
    pub(super) fn pan_to(&mut self, x: f64, y: f64) {
        self.pan = (x.clamp(-0.75, 0.75), y.clamp(-0.75, 0.75));
        self.paired("video-pan-x", self.pan.0);
        self.paired("video-pan-y", self.pan.1);
    }
    pub(super) fn zoom(&mut self, amount: f64, cx: i32, cy: i32) {
        if self.info.width == 0 {
            return;
        }
        let next = (self.state.zoom + amount).clamp(0., 4.);
        let old = 2f64.powf(self.state.zoom);
        let new = 2f64.powf(next);
        self.paired("video-zoom", next);
        let (left, top, w, h) = if self.compare.is_some() {
            let (wide, y, high) = self.view();
            (0, y, if self.wiping() { wide } else { wide / 2 }, high)
        } else {
            self.picture_frame()
        };
        let w = w.max(1);
        let u = ((cx - left).rem_euclid(w) as f64 / w as f64 - 0.5) * (1. / new - 1. / old);
        let v = ((cy - top) as f64 / h.max(1) as f64 - 0.5) * (1. / new - 1. / old);
        if next > 0. {
            self.pan_to(self.pan.0 + u, self.pan.1 + v);
        } else {
            self.pan_to(0., 0.);
        }
        self.state.zoom = next;
        self.notify(format!("Zoom {:.0}%   ·   0 resets", new * 100.));
    }
    pub(super) fn selected(&self, id: usize) -> isize {
        unsafe { SendMessageW(self.ctrl(id), LB_GETCURSEL, 0, 0) }
    }
    fn export(&mut self, id: usize) {
        let result = match id {
            SAVE_QUEUE => crate::media::encode_queue(&self.queue.files)
                .and_then(|encoded| workspace::save("Queue", "fioqueue", &encoded)),
            EXPORT_REVIEW => {
                let review = self.journal.packet();
                if review["items"].as_array().is_none_or(Vec::is_empty) {
                    self.notify("Add a note before exporting.");
                    return;
                }
                workspace::save(
                    "Review",
                    "json",
                    &serde_json::to_vec_pretty(&review).unwrap_or_default(),
                )
            }
            COPY => {
                let mut info = workspace::diagnostics(&self.info, &self.state, self.hardware);
                if let Some(b) = &self.compare {
                    info["comparison"] = serde_json::json!({
                        "linked_playback":b.transport.play,"b_audio_selected":b.audio_selected,
                        "b_muted":b.state.muted,"b_position_seconds":b.state.position,
                        "b_outside":b.outside,"b_offset_ms":b.offset*1000.,
                        "b_speed":b.state.speed,
                    });
                }
                workspace::save(
                    "Diagnostics",
                    "json",
                    &serde_json::to_vec_pretty(&info).unwrap_or_default(),
                )
            }
            _ => {
                let notes = self.journal.get(self.queue.playing());
                if notes.is_empty() {
                    self.notify("Add a note before exporting.");
                    return;
                }
                workspace::save("Notes", "md", core::export_notes(notes).as_bytes())
            }
        };
        match result {
            Ok(p) => {
                if id == EXPORT_REVIEW {
                    self.unsaved.clear();
                }
                if id == EXPORT
                    && let Some(file) = self.queue.playing()
                {
                    self.unsaved.remove(file);
                }
                self.notify(format!("Saved to Fio Exports  ·  {}", title(&p)));
            }
            Err(e) => self.notify(e.to_string()),
        }
    }
    pub(super) fn action(&mut self, id: usize) {
        if self.closing {
            return;
        }
        unsafe {
            match id {
                HELP | HELP_SHORTCUTS => self.open_tool(Drawer::Shortcuts),
                HELP_CENTER | HELP_CENTER_BUTTON => self.open_tool(Drawer::Help),
                HELP_DOCTOR => self.open_tool(Drawer::Doctor),
                HELP_ABOUT => self.open_tool(Drawer::About),
                OPEN_LICENSES => {
                    self.open_tool(Drawer::Licenses);
                    if self.drawer == Drawer::Licenses {
                        self.select_license(legal::Tab::Fio);
                    }
                }
                LEGAL_BACK => self.open_tool(Drawer::About),
                ABOUT_LICENSE | ABOUT_NOTICES if self.drawer == Drawer::Licenses => {
                    self.select_license(if id == ABOUT_LICENSE {
                        legal::Tab::Fio
                    } else {
                        legal::Tab::Notices
                    });
                }
                REVIEW_KEEP | REVIEW_DISCARD | REVIEW_SAVE => self.exit_review_choice(id),
                PICTURE_WINDOW => self.open_tool(Drawer::Picture),
                SOUND_WINDOW => self.open_tool(Drawer::Sound),
                CAPTIONS_WINDOW => self.open_tool(Drawer::Captions),
                CAPTIONS_RESET => self.apply_captions(core::Captions::default()),
                FRAME_WINDOW | FRAME_FROM_PICTURE => self.open_tool(Drawer::Framing),
                SOUND_RESET => self.reset_sound(),
                SOUND_MUTE => self.action(VOL),
                ASPECT_ORIGINAL => self.set_aspect(presentation::Shape::Original),
                ASPECT_CLASSIC => self.set_aspect(presentation::Shape::Classic),
                ASPECT_WIDE => self.set_aspect(presentation::Shape::Wide),
                ASPECT_SCOPE => self.set_aspect(presentation::Shape::Scope),
                ASPECT_SQUARE => self.set_aspect(presentation::Shape::Square),
                FRAME_ORIGINAL => self.set_shape(presentation::Shape::Original),
                FRAME_CLASSIC => self.set_shape(presentation::Shape::Classic),
                FRAME_WIDE => self.set_shape(presentation::Shape::Wide),
                FRAME_SCOPE => self.set_shape(presentation::Shape::Scope),
                FRAME_SQUARE => self.set_shape(presentation::Shape::Square),
                PAIR_PLAY if self.compare.is_some() => self.toggle_pair(),
                PAIR_VIEW if self.compare.is_some() => self.action(WIPE),
                COMPARE if self.compare.is_some() => self.end_compare(),
                PICTURE_ORIGINAL | PICTURE_RESET => self.set_picture(Default::default()),
                PICTURE_CINEMA => self.set_picture(crate::picture::Recipe {
                    cinema: true,
                    ..self.picture
                }),
                OPEN_STREAM => self.open_tool(Drawer::Network),
                CONNECT_STREAM if self.drawer == Drawer::Network => self.connect_stream(false),
                RETRY_STREAM => self.connect_stream(true),
                STOP_STREAM => self.stop_stream(),
                REJOIN_LIVE => self.rejoin_live(),
                CHECK_UPDATES => self.open_tool(Drawer::Updates),
                UPDATE_TRACK_STABLE => self.select_update_channel(crate::update::Channel::Stable),
                UPDATE_TRACK_NIGHTLY => self.select_update_channel(crate::update::Channel::Nightly),
                UPDATE_CHECK_BUTTON => self.update_job(None),
                UPDATE_DOWNLOAD if self.update_progress.is_some() => self.cancel_update(),
                UPDATE_DOWNLOAD if !self.private && self.update_task.is_none() => {
                    let page = if let Some(offer) = self.update_offer.clone() {
                        if crate::update::install::is_installed() {
                            self.update_job(Some(offer));
                            None
                        } else {
                            Some(offer.page.to_string())
                        }
                    } else {
                        self.update_page
                            .as_ref()
                            .filter(|p| p.channel == self.settings.update_channel)
                            .map(|page| page.url().to_owned())
                    };
                    if let Some(page) = page {
                        let result = ShellExecuteW(
                            self.hwnd,
                            w!("open"),
                            wide(&page).as_ptr(),
                            null(),
                            null(),
                            SW_SHOWNORMAL,
                        );
                        if (result as isize) <= 32 {
                            self.update_message = "Could not open your browser. Visit github.com/Nowalski/Fio/releases.".into();
                            self.layout_tool();
                        }
                    }
                }
                UPDATE_FOLDER if self.update_ready.is_some() => self.request_install(),
                CONTINUE if self.welcome_resume().is_some() => self.continue_saved(),
                RECENT_HOME => self.popup(RECENT),
                SKIP_FILE if self.welcome_next() => self.action(NEXT),
                OPEN_SAVED => self.action(LOAD_QUEUE),
                SAVE_SAVED if !self.queue.files.is_empty() => self.action(SAVE_QUEUE),
                DEMO if self.show_demo() => {
                    if let Some([a, b]) = self.demo.clone() {
                        self.initial_b = Some(b);
                        self.scan(vec![a], false, true);
                    }
                }
                OPEN | START | FOLDER | OPEN_FOLDER | ADD | LOAD_QUEUE | ADD_CAPTION | COMPARE
                | ADD_AUDIO => {
                    if id == COMPARE && self.compare.is_some() {
                        self.end_compare();
                        return;
                    }
                    if id == COMPARE
                        && (!self.loaded || !self.info.motion_video() || self.stream.is_some())
                    {
                        self.notify("Open a local video to compare cuts.");
                        return;
                    }
                    if matches!(id, ADD_CAPTION | ADD_AUDIO) && !self.loaded {
                        return;
                    }
                    PostMessageW(self.hwnd, PICK, id, 0);
                }
                SUB | SPEED | AUDIO | MORE | RECENT | CHAPTERS | DUAL_MENU | TIMELINE_MENU
                | MEDIA_MENU | PLAYBACK_MENU | REVIEW_MENU | QUEUE_ORDER_MENU | CAPTION_TUNING
                | AUDIO_SYNC_MENU | BOOKMARKS_MENU | SCENE_MENU | ASPECT_MENU => self.popup(id),
                BOOKMARK_ADD => self.bookmark_now(self.state.position),
                SCENE_IMPORT if self.local_viewing() => {
                    PostMessageW(self.hwnd, PICK, id, 0);
                }
                SCENE_UNLOAD => self.unload_scene_ranges(),
                SCENE_OFF => self.set_warning(crate::viewing::Warnings::Off),
                SCENE_ASK => self.set_warning(crate::viewing::Warnings::Ask),
                SCENE_AUTO => self.set_warning(crate::viewing::Warnings::Skip),
                SCENE_SKIP | SCENE_CONTINUE => self.select_scene_cue(id == SCENE_SKIP),
                _ if (BOOKMARK_JUMP..BOOKMARK_JUMP + crate::viewing::MAX_BOOKMARKS)
                    .contains(&id) =>
                {
                    self.bookmark_go(id - BOOKMARK_JUMP, false)
                }
                _ if (BOOKMARK_REMOVE..BOOKMARK_REMOVE + crate::viewing::MAX_BOOKMARKS)
                    .contains(&id) =>
                {
                    self.bookmark_go(id - BOOKMARK_REMOVE, true)
                }
                PREFERENCES => self.toggle(Drawer::Preferences),
                PREF_COMPACT | PREF_DARK | PREF_NEXT | PREF_HW | PREF_HISTORY | PREF_CLEAR
                | PREF_RESUME => self.preference(id),
                VOL => self.cmd(&["cycle", "mute"]),
                PREV | NEXT => self.move_queue(if id == PREV { -1 } else { 1 }),
                QUEUE_SHUFFLE if self.queue.files.len() > 1 => {
                    use std::hash::{BuildHasher, Hasher};
                    let seed = std::collections::hash_map::RandomState::new()
                        .build_hasher()
                        .finish();
                    self.queue.toggle_shuffle(seed);
                    self.layout();
                    self.notify(if self.queue.shuffled() {
                        "Shuffle on. Each file plays once per pass."
                    } else {
                        "Shuffle off. Playing in queue order."
                    });
                }
                QUEUE_PLAY_NEXT => self.move_queue(1),
                QUEUE_REPEAT if self.queue.files.len() > 1 => {
                    self.queue_repeat = !self.queue_repeat;
                    self.layout();
                    self.layout_tool();
                    self.notify(if !self.queue_repeat {
                        "Repeat queue off."
                    } else if !self.settings.auto_next {
                        "Repeat queue on for Next and Previous. Enable Play next automatically to loop at the end."
                    } else if self.repeat {
                        "Repeat queue on. Repeat file still takes priority."
                    } else {
                        "Repeat queue on. Starts another pass after the last file."
                    });
                }
                PLAY if self.loaded && self.info.still => self.action(NEXT),
                // An input during a pending open never launches another picker.
                PLAY if self.loading || (!self.loaded && self.job.is_some()) => {}
                PLAY if !self.loaded => self.action(OPEN),
                PLAY => {
                    if self.compare.is_some() {
                        self.toggle_pair();
                    } else if self.state.eof {
                        self.seek(0.);
                        self.set("pause", "no");
                    } else {
                        self.cmd(&["cycle", "pause"]);
                    }
                }
                FORWARD | BACK if self.loaded && self.info.width > 0 => {
                    if !self.state.paused || self.pair_playing() {
                        self.pause_for_review();
                    }
                    self.cmd(&[if id == FORWARD {
                        "frame-step"
                    } else {
                        "frame-back-step"
                    }]);
                }
                FULL => self.fullscreen(),
                LAB if self.loaded && self.stream.is_none() => self.toggle(Drawer::Lab),
                CLOCK if self.full.is_some() && self.timeline_enabled() => {
                    self.hud.remaining = !self.hud.remaining;
                    self.sync_labels();
                    self.hud_reveal(false);
                }
                CLOCK if self.full.is_none() && self.loaded && self.stream.is_none() => {
                    if self.drawer != Drawer::Lab {
                        self.toggle(Drawer::Lab);
                    }
                    SetFocus(self.ctrl(TIME));
                    SendMessageW(self.ctrl(TIME), EM_SETSEL, 0, -1);
                }
                QUEUE => self.toggle(Drawer::Queue),
                DETAILS if self.loaded => self.toggle(Drawer::Doctor),
                CLOSE => self.close_tool(true),
                LIST | QUEUE_PLAY_SELECTED => {
                    if let Some(i) = self.queue.selected(self.selected(LIST)) {
                        self.open_at(i, false);
                        if self.drawer == Drawer::Queue {
                            SetFocus(self.ctrl(LIST));
                        }
                    }
                }
                UP | DOWN | REMOVE => {
                    if let Some(i) = self.queue.selected(self.selected(LIST)) {
                        if id == REMOVE {
                            if self.queue.remove(i) {
                                self.refresh_queue(self.queue.current);
                                self.layout();
                            } else {
                                self.notify(
                                    "Choose a different file before removing the playing one.",
                                );
                            }
                        } else if let Some(j) = self.queue.slide(i, if id == UP { -1 } else { 1 }) {
                            self.refresh_queue(Some(j));
                            self.layout();
                        } else if !self.queue.query.is_empty() {
                            self.notify("Clear the filter before reordering.");
                        }
                    }
                }
                JUMP => {
                    if let Some(t) = parse_time(&text(self.ctrl(TIME)))
                        && t < self.state.duration
                    {
                        self.pause_for_review();
                        self.seek(t);
                        SetFocus(self.hwnd);
                    } else {
                        self.notify("Enter a time inside the file, e.g. 01:23.500");
                        SetFocus(self.ctrl(TIME));
                    }
                }
                AUTOFOCUS if self.loaded && self.stream.is_none() => {
                    self.pause_for_review();
                    if self.drawer != Drawer::Lab {
                        self.toggle(Drawer::Lab);
                    }
                    SetFocus(self.ctrl(ENTRY));
                }
                NOTE => {
                    let Some(file) = self.queue.playing().map(Path::to_owned) else {
                        return;
                    };
                    let s = text(self.ctrl(ENTRY));
                    if self.journal.add(file.clone(), self.state.position, &s) {
                        self.unsaved.insert(file);
                        SetWindowTextW(self.ctrl(ENTRY), w!(""));
                        self.refresh_notes();
                        self.notify("Note added   ·   Export to keep it");
                        SetFocus(self.hwnd);
                    } else {
                        self.notify("Enter a new note.");
                        SetFocus(self.ctrl(ENTRY));
                    }
                }
                NOTES | NOTES_DEL => {
                    let i = self.selected(NOTES) as usize;
                    if let Some(file) = self.queue.playing().map(Path::to_owned)
                        && let Some(notes) = self.journal.notes.get_mut(&file)
                        && i < notes.len()
                    {
                        if id == NOTES_DEL {
                            notes.remove(i);
                            if notes.is_empty() {
                                self.unsaved.remove(&file);
                            } else {
                                self.unsaved.insert(file);
                            }
                            self.refresh_notes();
                        } else {
                            let t = notes[i].at;
                            self.pause_for_review();
                            self.seek(t);
                            SetFocus(self.hwnd);
                        }
                    }
                }
                EXPORT | COPY | SAVE_QUEUE | EXPORT_REVIEW => self.export(id),
                EXPORT_FOLDER => {
                    if let Ok(dir) = workspace::savedir() {
                        ShellExecuteW(
                            self.hwnd,
                            w!("open"),
                            wide(&dir.to_string_lossy()).as_ptr(),
                            null(),
                            null(),
                            SW_SHOWNORMAL,
                        );
                    }
                }
                WIPE => {
                    if let Some(b) = &mut self.compare {
                        b.wipe = !b.wipe;
                        if !b.wipe {
                            self.clear_clip();
                        } else {
                            self.notify("Drag the seam   ·   Shift + arrows to nudge   ·   W returns to split");
                        }
                        self.layout();
                        SetFocus(self.hwnd);
                    }
                }
                STOP_COMPARE => self.end_compare(),
                OFFSET_MINUS | OFFSET_PLUS => {
                    self.pair_offset(if id == OFFSET_PLUS { 0.01 } else { -0.01 })
                }
                RESET_ZOOM => self.zoom(-4., 0, 0),
                AUDIO_EARLY | AUDIO_LATE | AUDIO_SYNC_RESET if self.info.motion_video() => {
                    let (delta, message) = match id {
                        AUDIO_EARLY => (Some(-0.05), "Moving audio earlier by 50 ms"),
                        AUDIO_LATE => (Some(0.05), "Moving audio later by 50 ms"),
                        _ => (None, "Resetting audio offset"),
                    };
                    self.engine.send(Command::AdjustAudioDelay(delta));
                    self.notify(message);
                }
                ROTATE | RESET_ROTATION if self.info.width > 0 && self.compare.is_none() => {
                    let angle = if id == RESET_ROTATION {
                        0
                    } else {
                        (self.state.rotation + 90) % 360
                    };
                    self.state.rotation = angle;
                    self.set("video-rotate", &angle.to_string());
                    self.notify(if id == RESET_ROTATION {
                        "Picture rotation reset"
                    } else {
                        "Rotated picture clockwise"
                    });
                }
                DEINTERLACE if self.info.motion_video() && self.compare.is_none() => {
                    self.state.deinterlace = !self.state.deinterlace;
                    self.set(
                        "deinterlace",
                        if self.state.deinterlace { "yes" } else { "no" },
                    );
                    self.notify(if self.state.deinterlace {
                        "Deinterlace on"
                    } else {
                        "Deinterlace off"
                    });
                }
                SCREENSHOT if self.loaded && self.info.width > 0 => {
                    match workspace::unique("Frame", "png") {
                        Ok(path) => self.engine.send(Command::Shot(path, false)),
                        Err(e) => self.notify(e.to_string()),
                    }
                }
                CLEAR | HISTORY => {
                    if id == HISTORY && !self.private {
                        self.settings.history = !self.settings.history;
                    }
                    self.resume_preloaded = None;
                    if id == CLEAR || !self.settings.history {
                        self.settings.clear_recent();
                        self.skip_current_history = true;
                    }
                    if !self.private && self.settings.write().is_err() {
                        self.notify("Couldn't clear history on disk.");
                    } else {
                        self.notify(if id == CLEAR {
                            "History cleared."
                        } else if self.settings.history {
                            "History enabled."
                        } else {
                            "History off and cleared."
                        });
                    }
                    self.layout();
                }
                ACCEL => {
                    self.settings.hardware = !self.settings.hardware;
                    self.notify("Decoder choice applies after restart.");
                }
                AUTONEXT => self.preference(PREF_NEXT),
                LOOP | REPEAT if self.loaded && !self.info.still => {
                    self.repeat = !self.repeat;
                    self.set("loop-file", if self.repeat { "inf" } else { "no" });
                    self.sync_labels();
                    if self.drawer == Drawer::Queue {
                        self.repaint_tool();
                    }
                    self.notify(if self.repeat {
                        "Repeat file on"
                    } else {
                        "Repeat file off"
                    });
                }
                MARK_A => self.timeline_loop_start(self.state.position),
                MARK_B => self.timeline_loop_end(self.state.position),
                REMOVE_LOOP => self.timeline_clear_loop(),
                TL_RESET => self.timeline_reset(),
                SUB_OFF => {
                    self.set("secondary-sid", "no");
                    self.set("sid", "no");
                }
                DUAL_OFF => self.set("secondary-sid", "no"),
                CAPTION_DELAY_RESET => self.set("sub-delay", "0"),
                TOP_DELAY_RESET => self.set("secondary-sub-delay", "0"),
                CAPTION_SIZE_RESET => self.adjust_caption(CAPTION_SIZE, 100),
                DUAL_EARLY | DUAL_LATE => self.cmd(&[
                    "add",
                    "secondary-sub-delay",
                    if id == DUAL_LATE { "0.1" } else { "-0.1" },
                ]),
                _ if (DUAL_TRACK..DUAL_TRACK + self.info.subs.len()).contains(&id) => {
                    let t = &self.info.subs[id - DUAL_TRACK];
                    if !t.selected && t.text_subtitle {
                        self.set("secondary-sid", &t.id.to_string());
                    }
                }
                DELAY_UP | DELAY_DOWN => self.cmd(&[
                    "add",
                    "sub-delay",
                    if id == DELAY_UP { "0.1" } else { "-0.1" },
                ]),
                SCALE_UP | SCALE_DOWN => self.adjust_caption(
                    CAPTION_SIZE,
                    if id == SCALE_UP {
                        self.settings.captions.size + 10
                    } else {
                        self.settings.captions.size - 10
                    },
                ),
                QUIT => {
                    PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                }
                GO_START => self.seek(0.),
                _ if (RATE..RATE + SPEEDS.len()).contains(&id) => {
                    self.set("speed", &SPEEDS[id - RATE].to_string())
                }
                _ if (AUD..AUD + self.info.audio_tracks.len()).contains(&id) => {
                    self.set("aid", &self.info.audio_tracks[id - AUD].id.to_string())
                }
                _ if (CAP..CAP + self.info.subs.len()).contains(&id) => {
                    self.set("sid", &self.info.subs[id - CAP].id.to_string())
                }
                _ if (FILES..FILES + self.settings.recent.len()).contains(&id) => self.scan(
                    vec![self.settings.recent[id - FILES].path.clone()],
                    false,
                    false,
                ),
                _ if (CHAP..CHAP + self.info.chapters.len()).contains(&id) => {
                    self.seek(self.info.chapters[id - CHAP].0)
                }
                _ => {}
            }
        }
    }
}

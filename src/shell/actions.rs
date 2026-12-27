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
    /// The sound output in use, as the menu names it.
    pub(super) fn device_name(&self) -> &str {
        match self
            .audio_devices
            .iter()
            .find(|(n, _)| *n == self.audio_device)
        {
            Some((name, about)) if name != "auto" => about,
            _ => "System default",
        }
    }
    /// Comparisons capture the clean picture only.
    fn frame_has_subtitles(&self) -> bool {
        self.loaded
            && self.info.width > 0
            && self.compare.is_none()
            && !self.captions_hidden
            && self.info.subs.iter().any(|t| t.selected || t.secondary)
    }
    fn pin_menu_item(&self) -> MenuItem {
        let label = if self.full.is_some() {
            "Keep on top (windowed only)"
        } else {
            "Keep on top"
        };
        (
            PIN_WINDOW,
            label.into(),
            self.full.is_none(),
            self.pin_window,
        )
    }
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
                enabled(AUDIO, "Audio tracks  ›\tA"),
                (
                    SUB,
                    "Subtitles  ›\tS".into(),
                    self.loaded && self.info.motion_video(),
                    false,
                ),
                (
                    CHAPTERS,
                    "Chapters  ›\tCtrl+J".into(),
                    self.timeline_enabled()
                        && (!self.info.chapters.is_empty() || self.local_viewing()),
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
                separator(),
                (
                    PICTURE_WINDOW,
                    "Picture and viewing look…\tP".into(),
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
                    SCOPES_WINDOW,
                    "Video scopes + HDR inspector\tCtrl+I".into(),
                    self.scope_available(),
                    self.drawer == Drawer::Scopes,
                ),
                normal(DECODE_TOOL, "Live decode and bitrate…"),
                separator(),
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
                self.pin_menu_item(),
                (
                    SLEEP_MENU,
                    "Sleep timer  ›\tZ".into(),
                    true,
                    self.sleep.armed(),
                ),
                normal(QUEUE, "Play queue\tQ"),
                (
                    PLAYBACK_MENU,
                    "Playback options  ›".into(),
                    self.loaded,
                    false,
                ),
                separator(),
                normal(OPEN, "Open media…\tCtrl+O"),
                normal(OPEN_STREAM, "Open network stream…\tCtrl+U"),
                normal(PREFERENCES, "Preferences\tCtrl+,"),
                normal(MORE, "More commands\tAlt+M"),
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
                items.extend([
                    separator(),
                    toggle(
                        REPLAY_GAIN,
                        "Even out music volume (ReplayGain)",
                        self.settings.replay_gain,
                    ),
                    toggle(
                        STEREO_MIX,
                        "Mix surround sound to stereo",
                        self.settings.stereo_mix,
                    ),
                    (
                        DEVICE_MENU,
                        format!("Sound output: {}", self.device_name()),
                        self.audio_devices.len() > 1,
                        false,
                    ),
                    normal(
                        ALANG_MENU,
                        &format!("Preferred language: {}", self.settings.audio_lang.name()),
                    ),
                ]);
                if self.info.motion_video() {
                    items.extend([
                        separator(),
                        normal(ADD_AUDIO, "Add an audio file…"),
                        (
                            AUDIO_SYNC_MENU,
                            "Audio synchronization".into(),
                            self.info.audio_tracks.iter().any(|t| t.selected),
                            false,
                        ),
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
                    (
                        AUTOSUB,
                        self.autosub_label(),
                        self.loaded && self.stream.is_none(),
                        false,
                    ),
                    (
                        EXPORT_SRT,
                        "Save generated subtitles as SRT…".into(),
                        self.generated_srt().is_some(),
                        false,
                    ),
                    (
                        TOGGLE_CAPTIONS,
                        "Temporarily hide subtitles\tH".into(),
                        self.info
                            .subs
                            .iter()
                            .any(|track| track.selected || track.secondary),
                        self.captions_hidden,
                    ),
                    separator(),
                    toggle(
                        SUB_OFF,
                        "Off",
                        !self.info.subs.iter().any(|s| s.selected || s.secondary),
                    ),
                ];
                for (i, t) in self.info.subs.iter().enumerate() {
                    items.push((CAP + i, t.label.clone(), !t.secondary, t.selected));
                }
                items.extend([
                    separator(),
                    (
                        SUB_SEARCH,
                        "Search subtitle lines…\tCtrl+F".into(),
                        self.info.motion_video(),
                        self.drawer == Drawer::Transcript,
                    ),
                    (
                        COPY_SUB_LINE,
                        "Copy subtitle line".into(),
                        self.info.subs.iter().any(|t| t.selected),
                        false,
                    ),
                    normal(CAPTIONS_WINDOW, "Appearance: size, position and color…"),
                    enabled(CAPTION_TUNING, "Subtitle timing"),
                    enabled(DUAL_MENU, "Second subtitle (top)"),
                    normal(
                        SLANG_MENU,
                        &format!("Preferred language: {}", self.settings.sub_lang.name()),
                    ),
                ]);
                items
            }
            DEVICE_MENU => {
                self.device_menu.replace(self.audio_devices.clone());
                self.audio_devices
                    .iter()
                    .take(64)
                    .enumerate()
                    .map(|(i, (name, about))| {
                        toggle(
                            DEVICE + i,
                            if name == "auto" {
                                "System default"
                            } else {
                                about
                            },
                            *name == self.audio_device,
                        )
                    })
                    .collect()
            }
            ALANG_MENU | SLANG_MENU => {
                let (base, now) = if id == ALANG_MENU {
                    (ALANG, self.settings.audio_lang)
                } else {
                    (SLANG, self.settings.sub_lang)
                };
                crate::languages::Lang::all()
                    .map(|lang| toggle(base + lang.index(), lang.name(), lang == now))
                    .collect()
            }
            CAPTION_COLOR_CHOICE => crate::caption_style::Color::ALL
                .iter()
                .enumerate()
                .map(|(i, color)| {
                    toggle(
                        CAPTION_COLOR + i,
                        color.label(),
                        self.settings.captions.color == *color,
                    )
                })
                .collect(),
            CAPTION_TUNING => vec![
                (
                    0,
                    format!("Current delay   {:+.2} s", self.state.delay),
                    false,
                    false,
                ),
                separator(),
                (
                    DELAY_DOWN,
                    "Earlier by 100 ms".into(),
                    self.info.subs.iter().any(|t| t.selected),
                    false,
                ),
                (
                    DELAY_UP,
                    "Later by 100 ms".into(),
                    self.info.subs.iter().any(|t| t.selected),
                    false,
                ),
                separator(),
                (
                    SUB_STEP_NEXT,
                    "Show the next line now".into(),
                    self.info.subs.iter().any(|t| t.selected),
                    false,
                ),
                (
                    SUB_STEP_PREV,
                    "Show the previous line now".into(),
                    self.info.subs.iter().any(|t| t.selected),
                    false,
                ),
                separator(),
                (
                    SUB_SPEED_MENU,
                    "Speed for another frame rate  ›".into(),
                    self.info.subs.iter().any(|t| t.selected),
                    false,
                ),
                (
                    CAPTION_DELAY_RESET,
                    "Reset subtitle delay".into(),
                    self.state.delay.abs() > 0.0001,
                    false,
                ),
            ],
            SUB_SPEED_MENU => {
                let now = crate::media::subtitle_speed(self.state.sub_speed);
                crate::media::SUBTITLE_SPEEDS
                    .iter()
                    .enumerate()
                    .map(|(i, (label, _))| toggle(SUB_SPEED + i, label, i == now))
                    .collect()
            }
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
                    (
                        DUAL_EARLY,
                        "Earlier by 100 ms".into(),
                        self.info.subs.iter().any(|t| t.secondary),
                        false,
                    ),
                    (
                        DUAL_LATE,
                        "Later by 100 ms".into(),
                        self.info.subs.iter().any(|t| t.secondary),
                        false,
                    ),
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
                    (
                        CROP_WINDOW,
                        "Crop black bars…\tC".into(),
                        self.crop_available(),
                        self.crop_applied(),
                    ),
                ]);
                result
            }
            CHAPTERS => {
                if self.info.chapters.is_empty() || !self.timeline_enabled() {
                    let mut items =
                        vec![(0, "No embedded chapters in this media".into(), false, false)];
                    if self.local_viewing() {
                        items.push(separator());
                        items.extend(self.intro_chapter_actions());
                    }
                    items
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
                        .chain(self.local_viewing().then_some(separator()))
                        .chain(self.intro_chapter_actions())
                        .collect()
                }
            }
            BOOKMARKS_MENU | BOOKMARK_REMOVE_MENU => {
                let remove = id == BOOKMARK_REMOVE_MENU;
                let ok = self.local_viewing() && !self.private;
                let mut items = Vec::new();
                if !remove {
                    items.push((BOOKMARK_ADD, "Bookmark here\tCtrl+B".into(), ok, false));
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
                let warnings = loaded && self.has_warning_ranges();
                vec![
                    (SCENE_EDITOR, "Edit scene markers…".into(), ok, false),
                    (
                        SCENE_EXPORT_BUTTON,
                        "Export scene markers".into(),
                        loaded,
                        false,
                    ),
                    (
                        SCENE_IMPORT,
                        "Import local scene markers…".into(),
                        ok,
                        false,
                    ),
                    (SCENE_UNLOAD, "Hide for this session".into(), loaded, false),
                    separator(),
                    (
                        SCENE_OFF,
                        "Warnings off".into(),
                        warnings,
                        self.warning_mode() == Warnings::Off,
                    ),
                    (
                        SCENE_ASK,
                        "Warn and let me skip".into(),
                        warnings,
                        self.warning_mode() == Warnings::Ask,
                    ),
                    (
                        SCENE_AUTO,
                        "Skip marked scenes automatically".into(),
                        warnings,
                        self.warning_mode() == Warnings::Skip,
                    ),
                    separator(),
                    (
                        0,
                        "Only explicitly marked scenes. No content detection.".into(),
                        false,
                        false,
                    ),
                ]
            }
            SCENE_TYPE => {
                use crate::viewing::Kind;
                [
                    (SCENE_KIND_WARNING, Kind::Warning),
                    (SCENE_KIND_INTRO, Kind::Intro),
                    (SCENE_KIND_ACTION, Kind::Action),
                ]
                .into_iter()
                .map(|(id, kind)| toggle(id, kind.label(), self.scene_kind() == kind))
                .collect()
            }
            RECENT => {
                let mut items = self
                    .settings
                    .recent
                    .iter()
                    .take(core::RECENT_SHOWN)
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
                items.extend([separator(), normal(CLEAR, "Clear recent files")]);
                items
            }
            MEDIA_MENU => vec![
                normal(OPEN_FOLDER, "Open folder…\tCtrl+Shift+O"),
                (
                    RECENT,
                    "Recent files  ›".into(),
                    !self.settings.recent.is_empty(),
                    false,
                ),
                separator(),
                normal(ADD, "Add to queue…\tCtrl+L"),
                normal(LOAD_QUEUE, "Open saved queue…"),
                (
                    SAVE_QUEUE,
                    "Save queue with full paths".into(),
                    !self.queue.files.is_empty(),
                    false,
                ),
                (
                    SAVE_PLAYLIST,
                    "Save queue as M3U8 playlist".into(),
                    !self.queue.files.is_empty(),
                    false,
                ),
                separator(),
                normal(EXPORT_FOLDER, "Open export folder"),
                (
                    DEMO,
                    "Try the Frame Lab demo".into(),
                    self.show_demo(),
                    false,
                ),
            ],
            PLAYBACK_MENU => vec![
                enabled(AUDIO, "Audio tracks  ›\tA"),
                (
                    SUB,
                    "Subtitles  ›\tS".into(),
                    self.info.motion_video(),
                    false,
                ),
                (
                    CHAPTERS,
                    "Chapters  ›\tCtrl+J".into(),
                    self.timeline_enabled()
                        && (!self.info.chapters.is_empty() || self.local_viewing()),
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
                separator(),
                (
                    SPEED,
                    "Playback speed  ›".into(),
                    self.loaded && !self.info.still,
                    false,
                ),
                (
                    LOOP,
                    "Repeat file\tR".into(),
                    self.loaded && !self.info.still,
                    self.repeat,
                ),
                normal(QUEUE_ORDER_MENU, "Queue and playback order  ›"),
                (
                    SLEEP_MENU,
                    "Sleep timer  ›\tZ".into(),
                    true,
                    self.sleep.armed(),
                ),
                separator(),
                (
                    MARK_A,
                    "Set loop start here".into(),
                    self.timeline_enabled(),
                    false,
                ),
                (
                    MARK_B,
                    "Set loop end here".into(),
                    self.mark.0.is_some(),
                    false,
                ),
                (
                    REMOVE_LOOP,
                    "Clear loop".into(),
                    self.mark.0.is_some(),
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
            ],
            QUEUE_ORDER_MENU => vec![
                normal(QUEUE, "Open play queue\tQ"),
                (
                    ADD_FOLLOWING,
                    "Add next files from this folder".into(),
                    self.playing_file().is_some() && self.job.is_none(),
                    false,
                ),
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
                    SCOPES_WINDOW,
                    "Video scopes + HDR inspector\tCtrl+I".into(),
                    self.scope_available(),
                    self.drawer == Drawer::Scopes,
                ),
                enabled(DETAILS, "Playback Doctor\tI"),
                separator(),
                (
                    SCREENSHOT,
                    "Save video frame\tCtrl+S".into(),
                    self.loaded && self.info.width > 0,
                    false,
                ),
                (
                    COPY_FRAME,
                    "Copy video frame\tCtrl+C".into(),
                    self.loaded && self.info.width > 0,
                    false,
                ),
                (
                    SCREENSHOT_SUBS,
                    "Save frame with subtitles".into(),
                    self.frame_has_subtitles(),
                    false,
                ),
                (
                    COPY_FRAME_SUBS,
                    "Copy frame with subtitles".into(),
                    self.frame_has_subtitles(),
                    false,
                ),
                (
                    COPY_TIME,
                    "Copy current time".into(),
                    self.timeline_enabled(),
                    false,
                ),
                (
                    SHOW_IN_FOLDER,
                    "Show file in folder".into(),
                    self.playing_file().is_some(),
                    false,
                ),
                (
                    EXPORT_REVIEW,
                    "Export all notes + filenames (JSON)".into(),
                    self.journal.notes.values().any(|n| !n.is_empty()),
                    false,
                ),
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
                    separator(),
                    normal(PLAYBACK_MENU, "Playback options  ›"),
                    normal(PICTURE_WINDOW, "Picture and viewing look\tP"),
                    normal(SOUND_WINDOW, "Sound and volume\tV"),
                    normal(REVIEW_MENU, "Review and snapshots  ›"),
                    separator(),
                    self.pin_menu_item(),
                    normal(PREFERENCES, "Preferences\tCtrl+,"),
                    (
                        CHECK_UPDATES,
                        "Check for updates…".into(),
                        // Also while downloading: the panel shows progress
                        // and Cancel.
                        true,
                        false,
                    ),
                    normal(HELP_CENTER, "Help and about"),
                    separator(),
                    normal(QUIT, "Close Fio\tCtrl+Q"),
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
            SLEEP_MENU => self.sleep_menu(),
            _ => Vec::new(),
        }
    }
    pub(super) fn popup(&self, id: usize) {
        unsafe {
            PostMessageW(self.hwnd, POPUP, id, -1);
        }
    }
    fn apply_window_pin(&self, pinned: bool) -> bool {
        if !windows_pin::set(self.hwnd, pinned) {
            return false;
        }
        // Demoting an owner also demotes its popups. Common-controls
        // tooltips are intentionally topmost even in a normal window.
        if !pinned {
            let _ = windows_pin::set(self.tip, true);
        }
        true
    }
    fn toggle_window_pin(&mut self) {
        if self.full.is_some() {
            return;
        }
        let pinned = !self.pin_window;
        if self.apply_window_pin(pinned) {
            self.pin_window = pinned;
            self.notify(if pinned {
                "Window pinned on top."
            } else {
                "Window unpinned."
            });
        } else {
            self.notify("Windows couldn’t change the player’s window order.");
        }
    }
    pub(super) fn fullscreen(&mut self) {
        self.preview_forget_window();
        if self.mini {
            return;
        }
        // No worker reply from the old output geometry should survive an
        // explicit fullscreen transition or reuse the old cursor position.
        self.suspend_scopes();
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
                let dpi = GetDpiForWindow(self.hwnd);
                SetWindowPlacement(self.hwnd, &original);
                // Back on a monitor with another scale, Windows resized the
                // window by the ratio of the two; place it once more.
                if GetDpiForWindow(self.hwnd) != dpi {
                    SetWindowPlacement(self.hwnd, &original);
                }
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
                if self.pin_window && !self.apply_window_pin(true) {
                    self.pin_window = false;
                    self.notify("Windows couldn’t restore Keep on top.");
                }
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
                // Fullscreen shouldn't pin over other applications. Keep the
                // windowed choice so Escape can restore it along with geometry.
                if self.pin_window && !self.apply_window_pin(false) {
                    self.notify("Windows couldn't take the player off Keep on top, so fullscreen didn't start.");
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
            self.raise_fullscreen_scopes();
        }
    }
    pub(super) fn sync_fullscreen_monitor(&mut self) {
        if self.full.is_none() || self.closing || self.moving {
            return;
        }
        unsafe {
            if IsIconic(self.hwnd) != 0 {
                return;
            }
            let mut current = RECT::default();
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            if GetWindowRect(self.hwnd, &mut current) == 0
                || GetMonitorInfoW(
                    MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                ) == 0
            {
                return;
            }
            let Some((x, y, w, h)) = fullscreen_fit(current, monitor.rcMonitor) else {
                return;
            };
            self.preview_forget_window();
            self.suspend_scopes();
            // A Shell move may keep the previous monitor's physical extent.
            // Resize only our borderless owner, keep the tool where the user
            // put it, and do not rewrite the saved windowed placement.
            if SetWindowPos(
                self.hwnd,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
            ) != 0
            {
                self.layout();
            }
        }
    }
    /// Shift+Page Up/Down.
    pub(super) fn chapter_step(&mut self, forward: bool) {
        if !self.timeline_enabled() {
            return;
        }
        if self.info.chapters.is_empty() {
            self.notify("This file has no chapters.");
            return;
        }
        match crate::chapter_meta::step(&self.info.chapters, self.state.position, forward) {
            Some((at, name)) => {
                let name = name.trim();
                let label = if name.is_empty() {
                    stamp(at, true)
                } else {
                    name.to_owned()
                };
                self.seek(at);
                self.notify(format!("Chapter: {label}"));
            }
            None if forward => self.notify("This is the last chapter."),
            None => self.seek(0.),
        }
    }
    /// 1 to 9: jump to 10% to 90% of the file.
    pub(super) fn seek_tenth(&mut self, n: u8) {
        if self.timeline_enabled()
            && let Some(span) = self.seek_span()
        {
            self.seek(span * f64::from(n) / 10.);
        }
    }
    pub(super) fn seek(&mut self, to: f64) {
        self.seek_to(to, false);
    }
    /// Arrow-key seeks: relative to a seek still on its way, so quick
    /// presses add up, and without the exact-frame step back.
    pub(super) fn seek_by(&mut self, delta: f64) {
        let base = self
            .seek_target
            .filter(|(_, at)| at.elapsed() < std::time::Duration::from_millis(1500))
            .map_or(self.state.position, |(t, _)| t);
        self.seek_to(base + delta, true);
    }
    fn seek_to(&mut self, to: f64, nudge: bool) {
        if self.loaded
            && to.is_finite()
            && let Some(span) = self.seek_span()
        {
            let max = (span - 0.001).max(0.);
            let target = self.protect_seek(to.clamp(0., max)).clamp(0., max);
            self.hdr_transport_changed();
            self.suspend_scopes();
            self.stage_pair_seek(target);
            self.seek_target = Some((target, std::time::Instant::now()));
            self.engine.send(if nudge {
                Command::Nudge(target)
            } else {
                Command::Seek(target)
            });
        }
    }
    pub(super) fn can_reconnect_audio(&self) -> bool {
        self.loaded
            && !self.loading
            && !self.state.seeking
            && !self.state.eof
            && self.compare.is_none()
            && !self.info.audio_out.is_empty()
            && self.info.audio_tracks.iter().any(|track| track.selected)
            && self.audio_reconnect != Some(self.source_generation)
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
        let anchor_x = if self.compare.is_some() && !self.wiping() && cx >= w {
            w
        } else {
            left
        };
        let shift = 1. / new - 1. / old;
        let u = zoom_anchor(cx, anchor_x, w) * shift;
        let v = zoom_anchor(cy, top, h) * shift;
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
            SAVE_PLAYLIST => crate::media::encode_playlist(&self.queue.files)
                .and_then(|encoded| workspace::save("Queue", "m3u8", &encoded)),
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
                let mut info =
                    workspace::diagnostics(&self.info, &self.state, self.effective_hwdec());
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
                let film = self.queue.playing().map(title).unwrap_or_default();
                let text = core::export_notes(&film, notes);
                workspace::save("Notes", "md", text.as_bytes())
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
            // Page links inside the panel can come back with Back.
            self.tool.link = matches!(
                id,
                HELP_SHORTCUTS
                    | HELP_CENTER_BUTTON
                    | HELP_DOCTOR
                    | HELP_ABOUT
                    | OPEN_LICENSES
                    | ABOUT_UPDATES
                    | FRAME_FROM_PICTURE
                    | PREF_ADVANCED
            ) && self.drawer != Drawer::None;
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
                LEGAL_BACK => self.tool_back(),
                ABOUT_UPDATES => self.open_tool(Drawer::Updates),
                ABOUT_LICENSE | ABOUT_NOTICES if self.drawer == Drawer::Licenses => {
                    self.select_license(if id == ABOUT_LICENSE {
                        legal::Tab::Fio
                    } else {
                        legal::Tab::Notices
                    });
                }
                REVIEW_KEEP | REVIEW_DISCARD | REVIEW_SAVE => self.exit_review_choice(id),
                PICTURE_WINDOW => self.open_tool(Drawer::Picture),
                SCOPES_WINDOW if self.scope_available() => self.toggle(Drawer::Scopes),
                SCOPE_QUAD..=SCOPE_HIST if self.drawer == Drawer::Scopes => {
                    self.scopes.mode = id;
                    self.layout_tool();
                }
                HDR_MEASURE => self.measure_hdr(),
                SOUND_WINDOW => self.open_tool(Drawer::Sound),
                DECODE_TOOL => self.open_tool(Drawer::Decode),
                DECODE_GPU | DECODE_CPU => self.choose_decode(id == DECODE_GPU),
                DECODE_OVERLAY => self.toggle_decode_overlay(),
                CAPTIONS_WINDOW => self.open_tool(Drawer::Captions),
                TAB_PICTURE | TAB_SOUND | TAB_CAPTIONS => {
                    self.open_tool(match id {
                        TAB_PICTURE => Drawer::Picture,
                        TAB_SOUND => Drawer::Sound,
                        _ => Drawer::Captions,
                    });
                    // Stay on the tab, as a tab strip does.
                    self.focus_quiet(id);
                }
                CAPTIONS_RESET => self.apply_captions(core::Captions::default()),
                CAPTION_COLOR_CHOICE if self.drawer == Drawer::Captions => self.popup(id),
                _ if self.drawer == Drawer::Captions
                    && (CAPTION_COLOR..CAPTION_COLOR + crate::caption_style::Color::ALL.len())
                        .contains(&id) =>
                {
                    let mut chosen = self.settings.captions;
                    chosen.color = crate::caption_style::Color::ALL[id - CAPTION_COLOR];
                    self.apply_captions(chosen);
                }
                FRAME_WINDOW | FRAME_FROM_PICTURE => self.open_tool(Drawer::Framing),
                SOUND_RESET => self.reset_sound(),
                SOUND_DIALOGUE => self.toggle_dialogue(),
                SOUND_MUTE => self.action(VOL),
                SOUND_OUTPUT => self.popup(DEVICE_MENU),
                PREF_ALANG => self.popup(ALANG_MENU),
                PREF_SLANG => self.popup(SLANG_MENU),
                PREF_ADVANCED => self.open_tool(Drawer::Advanced),
                SOUND_RECONNECT if self.can_reconnect_audio() => {
                    let tag = self.source_generation;
                    self.audio_reconnect = Some(tag);
                    self.engine.send(Command::ReconnectAudio(tag));
                    self.layout_tool();
                }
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
                RETRY_MEDIA if self.welcome_retry() => {
                    if self.stream.is_some() {
                        self.connect_stream(true);
                    } else if let Some(index) = self.queue.current {
                        self.open_at(index, false);
                    }
                }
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
                | AUDIO_SYNC_MENU | BOOKMARKS_MENU | SCENE_MENU | ASPECT_MENU | SLEEP_MENU
                | ALANG_MENU | SLANG_MENU | DEVICE_MENU => self.popup(id),
                SLEEP_OFF | SLEEP_END | SLEEP_EXTEND | SLEEP_BADGE => self.sleep_action(id),
                _ if (SLEEP_PRESET..SLEEP_PRESET + sleep::PRESETS.len()).contains(&id) => {
                    self.sleep_action(id)
                }
                SUB_SEARCH if self.loaded && self.info.motion_video() => {
                    self.toggle(Drawer::Transcript)
                }
                CUE_GO => self.cue_play_selected(),
                CUE_COPY => self.cue_copy_selected(),
                AUTOSUB => self.autosub_click(),
                EXPORT_SRT if self.generated_srt().is_some() => {
                    PostMessageW(self.hwnd, PICK, EXPORT_SRT, 0);
                }
                CUE_LOAD if self.loaded => {
                    self.cue_expect_reload();
                    PostMessageW(self.hwnd, PICK, ADD_CAPTION, 0);
                }
                SUB_SEARCH => self.notify("Open a video to search its subtitle lines."),
                CROP_WINDOW if self.crop_available() || self.crop_applied() => {
                    self.toggle(Drawer::Crop)
                }
                CROP_WINDOW => self.notify(if self.compare.is_some() {
                    "Comparison always shows the full frame."
                } else if self.loaded && self.info.motion_video() {
                    "Crop is available only for unrotated video."
                } else {
                    "Open a video to crop black bars."
                }),
                CROP_DETECT => self.crop_detect(),
                CROP_APPLY => self.crop_apply(),
                CROP_RESET => self.crop_reset(true),
                BOOKMARK_ADD => self.bookmark_now(self.state.position),
                SCENE_EDITOR => self.scene_begin(),
                INTRO_FROM_CHAPTER => {
                    if let Some(range) = self.chapter_intro_range() {
                        self.set_intro_draft(Some(range));
                    }
                }
                INTRO_MARK => {
                    self.set_intro_draft(None);
                }
                INTRO_FIND => self.find_intro(),
                INTRO_CANCEL => self.cancel_intro_scan(true),
                INTRO_REVIEW => self.review_intro_guess(),
                SCENE_NEW if self.drawer == Drawer::Scenes => {
                    self.scene_draft(None);
                    SetFocus(self.ctrl(SCENE_LABEL));
                }
                SCENE_TYPE if self.drawer == Drawer::Scenes => self.popup(id),
                SCENE_KIND_WARNING => self.scene_choose_kind(crate::viewing::Kind::Warning),
                SCENE_KIND_INTRO => self.scene_choose_kind(crate::viewing::Kind::Intro),
                SCENE_KIND_ACTION => self.scene_choose_kind(crate::viewing::Kind::Action),
                SCENE_START_NOW => self.scene_now(SCENE_FROM),
                SCENE_END_NOW => self.scene_now(SCENE_UNTIL),
                SCENE_SAVE_MARKER => self.scene_save(false),
                SCENE_REMOVE_MARKER => self.scene_save(true),
                SCENE_EXPORT_BUTTON => self.scene_export(),
                SCENE_IMPORT | SCENE_IMPORT_BUTTON if self.local_viewing() => {
                    PostMessageW(self.hwnd, PICK, SCENE_IMPORT, 0);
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
                PIN_WINDOW => self.toggle_window_pin(),
                PREFERENCES => self.toggle(Drawer::Preferences),
                PREF_COMPACT
                | PREF_DARK
                | PREF_NEXT
                | PREF_HW
                | PREF_HISTORY
                | PREF_CLEAR
                | PREF_AUTO_INTRO
                | PREF_RESUME
                | PREF_SKIP_INTROS..=PREF_SKIP_CREDITS => self.preference(id),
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
                    if self.state.paused {
                        self.hdr_transport_changed();
                    }
                    if self.compare.is_some() {
                        self.toggle_pair();
                    } else if self.state.eof {
                        self.seek(0.);
                        self.set("pause", "no");
                    } else {
                        self.cmd(&["cycle", "pause"]);
                        self.click_toggled = true;
                    }
                }
                // Not on still pictures or cover art, which have no next frame
                // (the buttons are already off there).
                FORWARD | BACK if self.loaded && self.info.motion_video() => {
                    self.hdr_transport_changed();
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
                CLOCK | GO_TO_TIME
                    if (id == GO_TO_TIME || self.full.is_none())
                        && self.loaded
                        && self.stream.is_none() =>
                {
                    self.open_tool(Drawer::Lab);
                    // Unsaved scene edits can keep their panel open.
                    if self.drawer == Drawer::Lab {
                        SetFocus(self.ctrl(TIME));
                        SendMessageW(self.ctrl(TIME), EM_SETSEL, 0, -1);
                    }
                }
                QUEUE => self.toggle(Drawer::Queue),
                DETAILS if self.loaded => self.toggle(Drawer::Doctor),
                CLOSE => self.close_tool(true),
                LIST | QUEUE_PLAY_SELECTED => {
                    self.queue_enter();
                    if self.drawer == Drawer::Queue && !self.queue.filtered.is_empty() {
                        SetFocus(self.ctrl(LIST));
                    }
                }
                UP | DOWN | REMOVE => {
                    let row = self.selected(LIST);
                    if let Some(i) = self.queue.selected(row) {
                        if id == REMOVE {
                            let failed = self.can_remove_failed_queue_item(i);
                            let removed = if failed {
                                self.queue.remove_failed(i)
                            } else {
                                self.queue.remove(i)
                            };
                            if removed {
                                if failed {
                                    self.fail = None;
                                    SetWindowTextW(self.hwnd, w!("Fio Player"));
                                }
                                // Stay at this place in the list, so the
                                // next Delete takes the next file.
                                let last = self.queue.filtered.len() as isize - 1;
                                self.refresh_queue(self.queue.selected(row.min(last)));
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
                    if self.drawer == Drawer::Lab {
                        SetFocus(self.ctrl(ENTRY));
                    }
                }
                NOTE if self.loaded && !self.loading && self.stream.is_none() => {
                    let Some(file) = self.queue.playing().map(Path::to_owned) else {
                        return;
                    };
                    self.edit_note();
                    if self.journal.submit_draft(&file) {
                        self.unsaved.insert(file);
                        SetWindowTextW(self.ctrl(ENTRY), w!(""));
                        self.refresh_notes();
                        self.layout_tool();
                        self.notify("Note added   ·   Export to keep it");
                        SetFocus(self.hwnd);
                    } else {
                        self.notify(if self.journal.draft(Some(&file)).is_some() {
                            "This note already exists at that time."
                        } else {
                            "Enter a new note."
                        });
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
                            self.layout_tool();
                        } else {
                            let t = notes[i].at;
                            self.pause_for_review();
                            self.seek(t);
                            SetFocus(self.hwnd);
                        }
                    }
                }
                EXPORT | COPY | SAVE_QUEUE | SAVE_PLAYLIST | EXPORT_REVIEW => self.export(id),
                EXPORT_FOLDER => {
                    let opened = workspace::savedir().is_ok_and(|dir| {
                        ShellExecuteW(
                            self.hwnd,
                            w!("open"),
                            wide(&dir.to_string_lossy()).as_ptr(),
                            null(),
                            null(),
                            SW_SHOWNORMAL,
                        ) as isize
                            > 32
                    });
                    if !opened {
                        self.notify("Couldn't open the export folder.");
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
                    // Withdraw an unrotated crop before the picture turns.
                    self.crop_sync();
                    self.set("video-rotate", &angle.to_string());
                    if self.drawer == Drawer::Crop {
                        self.layout_tool();
                    }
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
                SCREENSHOT | SCREENSHOT_SUBS if self.loaded && self.info.width > 0 => {
                    match workspace::unique("Frame", "png") {
                        Ok(path) => {
                            self.engine
                                .send(Command::Shot(path, false, id == SCREENSHOT_SUBS))
                        }
                        Err(e) => self.notify(e.to_string()),
                    }
                }
                COPY_FRAME | COPY_FRAME_SUBS if self.loaded && self.info.width > 0 => {
                    self.engine.send(Command::CopyFrame(id == COPY_FRAME_SUBS))
                }
                COPY_SUB_LINE if self.loaded => self.engine.send(Command::CopySubtitle),
                SUB_STEP_NEXT | SUB_STEP_PREV if self.info.subs.iter().any(|t| t.selected) => {
                    self.engine.send(Command::StepSubtitle(id == SUB_STEP_NEXT));
                }
                ADD_FOLLOWING => self.add_following(),
                REPLAY_GAIN => self.toggle_replay_gain(),
                STEREO_MIX => self.toggle_stereo(),
                COPY_TIME if self.timeline_enabled() => {
                    let at = crate::media::exact_time(self.state.position);
                    self.notify(match session::copy_text(self.hwnd, &at) {
                        Ok(()) => format!("Copied {at}"),
                        Err(e) => e,
                    });
                }
                _ if (SUB_SPEED..SUB_SPEED + crate::media::SUBTITLE_SPEEDS.len()).contains(&id) => {
                    let (label, speed) = crate::media::SUBTITLE_SPEEDS[id - SUB_SPEED];
                    self.set("sub-speed", &format!("{speed:.6}"));
                    self.state.sub_speed = speed;
                    self.notify(format!("Subtitles: {}", label.to_lowercase()));
                }
                COPY_FRAME | SCREENSHOT => self.notify("Open a video to copy or save a frame."),
                SHOW_IN_FOLDER => {
                    if let Some(file) = self.playing_file() {
                        // Explorer opens the folder with the file selected.
                        let args = format!("/select,\"{}\"", file.display());
                        let result = ShellExecuteW(
                            self.hwnd,
                            w!("open"),
                            w!("explorer.exe"),
                            wide(&args).as_ptr(),
                            null(),
                            SW_SHOWNORMAL,
                        );
                        if (result as isize) <= 32 {
                            self.notify("Couldn't open the folder.");
                        }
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
                            "Recent files cleared."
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
                    self.sleep_repeat_changed();
                }
                MARK_A => self.timeline_loop_start(self.state.position),
                MARK_B => self.timeline_loop_end(self.state.position),
                REMOVE_LOOP => self.timeline_clear_loop(),
                TL_RESET => self.timeline_reset(),
                TOGGLE_CAPTIONS if self.info.subs.iter().any(|t| t.selected || t.secondary) => {
                    self.set_captions_hidden(!self.captions_hidden);
                    self.notify(if self.captions_hidden {
                        "Subtitles hidden. Press H to show."
                    } else {
                        "Subtitles shown."
                    });
                }
                SUB_OFF => {
                    self.set("secondary-sid", "no");
                    self.set("sid", "no");
                }
                DUAL_OFF => self.set("secondary-sid", "no"),
                CAPTION_DELAY_RESET => {
                    self.set("sub-delay", "0");
                    self.notify("Subtitle delay reset.");
                }
                TOP_DELAY_RESET => {
                    self.set("secondary-sub-delay", "0");
                    self.notify("Top subtitle delay reset.");
                }
                CAPTION_SIZE_RESET => self.adjust_caption(CAPTION_SIZE, 100),
                DUAL_EARLY | DUAL_LATE => {
                    let step = if id == DUAL_LATE { 0.1 } else { -0.1 };
                    self.cmd(&[
                        "add",
                        "secondary-sub-delay",
                        if step > 0. { "0.1" } else { "-0.1" },
                    ]);
                    self.state.secondary_delay =
                        ((self.state.secondary_delay + step) * 10.).round() / 10.;
                    self.notify(format!(
                        "Top subtitle delay {:+.1} s",
                        self.state.secondary_delay
                    ));
                }
                _ if (DUAL_TRACK..DUAL_TRACK + self.info.subs.len()).contains(&id) => {
                    let t = &self.info.subs[id - DUAL_TRACK];
                    if !t.selected && t.text_subtitle {
                        self.set("secondary-sid", &t.id.to_string());
                        self.set_captions_hidden(false);
                    }
                }
                DELAY_UP | DELAY_DOWN => {
                    if !self.info.subs.iter().any(|t| t.selected) {
                        self.notify("Turn on subtitles to change their timing.");
                    } else {
                        let step = if id == DELAY_UP { 0.1 } else { -0.1 };
                        self.cmd(&["add", "sub-delay", if step > 0. { "0.1" } else { "-0.1" }]);
                        // Shown at once; the engine's next state confirms it.
                        self.state.delay = ((self.state.delay + step) * 10.).round() / 10.;
                        self.notify(format!("Subtitle delay {:+.1} s", self.state.delay));
                    }
                }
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
                    // A speed chosen while D is held stays after release.
                    self.hold_speed = None;
                    self.set("speed", &SPEEDS[id - RATE].to_string())
                }
                _ if (DEVICE..DEVICE + 64).contains(&id) => {
                    let Some((name, about)) = self.device_menu.borrow().get(id - DEVICE).cloned()
                    else {
                        return;
                    };
                    let name = if name == "auto" { String::new() } else { name };
                    self.engine.send(Command::AudioDevice(Some(name.clone())));
                    self.settings.audio_device = name.clone();
                    let label = if name.is_empty() {
                        "the system default"
                    } else {
                        &about
                    };
                    if !self.private && self.settings.write().is_err() {
                        self.notify("Changed for this session. Couldn't save preferences.");
                    } else {
                        self.notify(format!("Sound plays through {label}"));
                    }
                    self.layout_tool();
                }
                _ if (ALANG..ALANG + crate::languages::Lang::COUNT).contains(&id)
                    || (SLANG..SLANG + crate::languages::Lang::COUNT).contains(&id) =>
                {
                    let audio = id < SLANG;
                    let Some(lang) =
                        crate::languages::Lang::from_index(id - if audio { ALANG } else { SLANG })
                    else {
                        return;
                    };
                    if audio {
                        self.settings.audio_lang = lang;
                    } else {
                        self.settings.sub_lang = lang;
                    }
                    self.apply_languages();
                    if !self.private && self.settings.write().is_err() {
                        self.notify("Changed for this session. Couldn't save preferences.");
                    } else {
                        self.notify(lang.chosen_message(audio));
                    }
                    self.layout_tool();
                }
                _ if (AUD..AUD + self.info.audio_tracks.len()).contains(&id) => {
                    self.set("aid", &self.info.audio_tracks[id - AUD].id.to_string())
                }
                _ if (CAP..CAP + self.info.subs.len()).contains(&id) => {
                    let track = &self.info.subs[id - CAP];
                    if !track.secondary {
                        self.set("sid", &track.id.to_string());
                        self.set_captions_hidden(false);
                    }
                }
                _ if (FILES..FILES + self.settings.recent.len().min(core::RECENT_SHOWN))
                    .contains(&id) =>
                {
                    self.scan(
                        vec![self.settings.recent[id - FILES].path.clone()],
                        false,
                        false,
                    )
                }
                _ if (CHAP..CHAP + self.info.chapters.len()).contains(&id) => {
                    self.seek(self.info.chapters[id - CHAP].0)
                }
                _ => {}
            }
        }
    }
}

fn fullscreen_fit(current: RECT, target: RECT) -> Option<(i32, i32, i32, i32)> {
    let coords = |r: RECT| (r.left, r.top, r.right, r.bottom);
    let w = target.right.checked_sub(target.left)?;
    let h = target.bottom.checked_sub(target.top)?;
    (w > 0 && h > 0 && coords(current) != coords(target)).then_some((target.left, target.top, w, h))
}

#[cfg(test)]
mod fullscreen_geometry_tests {
    use super::*;

    #[test]
    fn preserves_signed_monitor_origin_and_corrects_old_surface_size() {
        let left = RECT {
            left: -2560,
            top: 0,
            right: 0,
            bottom: 1440,
        };
        let right = RECT {
            left: 0,
            top: 0,
            right: 3440,
            bottom: 1440,
        };
        let misplaced = RECT {
            left: -2550,
            top: 0,
            right: 890,
            bottom: 1440,
        };
        assert_eq!(
            fullscreen_fit(misplaced, left),
            Some((-2560, 0, 2560, 1440))
        );
        assert_eq!(fullscreen_fit(left, right), Some((0, 0, 3440, 1440)));
        assert_eq!(fullscreen_fit(right, right), None);
        assert_eq!(fullscreen_fit(right, RECT::default()), None);
    }
}

fn zoom_anchor(cursor: i32, origin: i32, span: i32) -> f64 {
    let span = span.max(1);
    f64::from(cursor.saturating_sub(origin).clamp(0, span)) / f64::from(span) - 0.5
}

#[cfg(test)]
mod zoom_anchor_tests {
    use super::zoom_anchor;

    #[test]
    fn letterbox_and_picture_edges_do_not_wrap() {
        assert_eq!(zoom_anchor(80, 100, 400), -0.5);
        assert_eq!(zoom_anchor(100, 100, 400), -0.5);
        assert_eq!(zoom_anchor(300, 100, 400), 0.);
        assert_eq!(zoom_anchor(500, 100, 400), 0.5);
        assert_eq!(zoom_anchor(590, 100, 400), 0.5);
    }
}

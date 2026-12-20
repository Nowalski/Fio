//! Layout uses DIPs; only the final conversion touches device pixels.
use super::*;
pub(super) const TOP: i32 = 56;
pub(super) const FOOT: i32 = 96;
impl App {
    pub(super) fn welcome_recent(&self) -> bool {
        !self.loaded
            && !self.loading
            && !self.dead
            && self.job.is_none()
            && !self.private
            && self.settings.history
            && !self.settings.recent.is_empty()
    }
    pub(super) fn welcome_resume(&self) -> Option<&core::Recent> {
        (self.welcome_recent() && self.fail.is_none())
            .then(|| self.settings.continue_item())
            .flatten()
    }
    pub(super) fn welcome_next(&self) -> bool {
        self.fail.is_some()
            && !self.loaded
            && !self.loading
            && !self.dead
            && self.job.is_none()
            && self.queue_neighbor(1).is_some()
    }
    pub(super) fn welcome_retry(&self) -> bool {
        self.fail.is_some()
            && !self.loaded
            && !self.dead
            && !self.loading
            && self.job.is_none()
            && (self.stream.is_some() || (self.queue.playing().is_some() && !self.welcome_next()))
    }
    fn welcome_center(&self, top: i32, height: i32) -> i32 {
        let extra_row = self.welcome_recent() || self.welcome_next() || self.welcome_retry();
        top + height / 2 - if height > 370 { 10 } else { 0 } - if extra_row { 36 } else { 0 }
    }
    fn welcome_buttons(
        &self,
        view: i32,
        top: i32,
        height: i32,
        place: &mut impl FnMut(usize, i32, i32, i32, i32, bool),
    ) {
        let cy = self.welcome_center(top, height);
        let x = view / 2;
        let y = cy + 46;
        let enabled = !self.dead && self.job.is_none();
        place(START, x - 142, y, 136, 44, enabled);
        place(FOLDER, x + 6, y, 136, 44, enabled);
        let resume = self.welcome_resume();
        let next = self.welcome_next();
        let recent = self.welcome_recent();
        let retry = self.welcome_retry();
        let wide_action = resume.is_some() || next || retry;
        if retry {
            self.name(
                RETRY_MEDIA,
                if self.stream.is_some() {
                    "Retry stream"
                } else {
                    "Retry file"
                },
            );
        }
        if let Some(r) = resume {
            self.name(
                CONTINUE,
                &format!("Continue at {}  ·  {}", stamp(r.pos, false), title(&r.path)),
            );
        }
        if wide_action {
            place(
                if retry {
                    RETRY_MEDIA
                } else if next {
                    SKIP_FILE
                } else {
                    CONTINUE
                },
                x - if recent { 142 } else { 88 },
                y + 53,
                176,
                36,
                true,
            );
        }
        if recent {
            place(
                RECENT_HOME,
                x + if wide_action { 42 } else { -60 },
                y + 53,
                if wide_action { 100 } else { 120 },
                36,
                true,
            );
        }
        let demo_y = y + if resume.is_some() {
            117
        } else if recent || next || retry {
            93
        } else {
            54
        };
        if self.show_demo() && demo_y + 34 <= top + height - 6 {
            place(DEMO, x - 110, demo_y, 220, 34, true);
        }
    }
    pub(super) fn wiping(&self) -> bool {
        self.compare.as_ref().is_some_and(|b| b.wipe)
    }
    pub(super) fn seam(&self) -> i32 {
        let (view, _, _) = self.view();
        (view as f64 * self.compare.as_ref().map(|b| b.divider).unwrap_or(0.5)).round() as i32
    }
    pub(super) fn clear_clip(&self) {
        unsafe {
            for window in [self.video, self.video_b] {
                SetWindowRgn(window, null_mut(), 1);
            }
        }
    }
    /// Clip two equal-size child surfaces. Moving the seam neither reallocates a
    /// swapchain nor restarts a decoder. On success Win32 owns each HRGN.
    fn clip_wipe(&self) -> bool {
        if !self.wiping() {
            return true;
        }
        let (view, _, h) = self.view();
        let x = px(self.seam(), self.dpi);
        let (w, h) = (px(view, self.dpi), px(h, self.dpi));
        for (window, l, r) in [(self.video, 0, x - 1), (self.video_b, x + 1, w)] {
            unsafe {
                let region = CreateRectRgn(l, 0, r, h);
                if region.is_null() {
                    return false;
                }
                if SetWindowRgn(window, region, 1) == 0 {
                    DeleteObject(region);
                    return false;
                }
            }
        }
        true
    }
    pub(super) fn move_seam(&mut self, x: i32) {
        if !self.wiping() {
            return;
        }
        let (view, top, h) = self.view();
        if let Some(b) = &mut self.compare {
            b.divider = (x as f64 / view.max(1) as f64).clamp(0.02, 0.98);
        }
        if !self.clip_wipe() {
            self.action(WIPE);
            self.notify("Wipe unavailable. Using split view.");
        }
        self.partial(0, top, view, h);
    }
    pub(super) fn view(&self) -> (i32, i32, i32) {
        if self.full.is_some() {
            return (self.w, 0, self.h);
        }
        let top = TOP + if self.compare.is_some() { 38 } else { 0 };
        (self.w, top, self.h - top - FOOT)
    }
    pub(super) fn timeline(&self) -> (i32, i32, i32) {
        if self.hud_open() {
            self.hud_seek()
        } else {
            (22, self.h - 77, self.w - 44)
        }
    }
    pub(super) fn volume(&self) -> (i32, i32, i32) {
        if self.hud_open() {
            self.hud_volume()
        } else if self.mini {
            (55, self.h - 31, 48)
        } else {
            (60, self.h - 36, if self.w >= 880 { 86 } else { 52 })
        }
    }
    pub(super) fn show(&self, id: usize, x: i32, y: i32, w: i32, h: i32, enabled: bool) {
        unsafe {
            let c = self.ctrl(id);
            let r = rect(self.dpi, x, y, w, h);
            let active = matches!(
                (id, self.drawer),
                (QUEUE, Drawer::Queue)
                    | (LAB, Drawer::Lab)
                    | (DETAILS, Drawer::Doctor)
                    | (PREFERENCES, Drawer::Preferences)
            ) || (id == REPEAT && self.repeat)
                || self.pref_value(id);
            let visual_change = (GetWindowLongPtrW(c, GWLP_USERDATA) != 0) != active
                || (IsWindowEnabled(c) != 0) != enabled;
            if visual_change {
                // A disabled focus target would leave keys with no owner.
                if !enabled && GetFocus() == c {
                    SetFocus(self.hwnd);
                }
                SetWindowLongPtrW(c, GWLP_USERDATA, active as _);
                EnableWindow(c, i32::from(enabled));
            }
            // Moving an HWND keeps its client-relative child layout. Don't
            // issue fresh SWP_SHOWWINDOW or redraw for unchanged children.
            let mut former = RECT::default();
            GetWindowRect(c, &mut former);
            MapWindowPoints(null_mut(), self.hwnd, (&mut former as *mut RECT).cast(), 2);
            if IsWindowVisible(c) != 0
                && former.left == r.left
                && former.top == r.top
                && former.right == r.right
                && former.bottom == r.bottom
            {
                if visual_change {
                    InvalidateRect(c, null(), 0);
                }
                return;
            }
            SetWindowPos(
                c,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(c, null(), 0);
        }
    }
    pub(super) fn layout(&mut self) {
        self.sync_windows_transport();
        unsafe {
            let mut r = RECT::default();
            GetClientRect(self.hwnd, &mut r);
            if r.right <= 0 || r.bottom <= 0 {
                return;
            }
            let dpi = GetDpiForWindow(self.hwnd).max(96) as i32;
            self.dpi = dpi;
            self.layout_tool();
            self.w = dp(r.right, dpi);
            self.h = dp(r.bottom, dpi);
            if self.mini {
                self.layout_mini();
                self.layout_scene_cue();
                self.sync_decode_view();
                return;
            }
            let (w, h) = (self.w, self.h);
            let (view, top, height) = self.view();
            let pending = self.loading || self.loaded;
            let dual = self.compare.is_some();
            let (left, y, width, video_h) = if dual {
                (
                    0,
                    top,
                    if self.wiping() { view } else { (view - 2) / 2 },
                    height,
                )
            } else {
                self.picture_frame()
            };
            let video_rect = rect(dpi, left, y, width, video_h);
            let (vw, vh) = (
                video_rect.right - video_rect.left,
                video_rect.bottom - video_rect.top,
            );
            let place_video = |win: HWND, x: i32, visible: bool| {
                SetWindowPos(
                    win,
                    null_mut(),
                    x,
                    video_rect.top,
                    vw,
                    vh,
                    SWP_NOZORDER
                        | SWP_NOACTIVATE
                        | if visible {
                            SWP_SHOWWINDOW
                        } else {
                            SWP_HIDEWINDOW
                        },
                );
            };
            place_video(
                self.video,
                video_rect.left,
                pending && (self.info.width != 0 || self.loading),
            );
            place_video(
                self.video_b,
                if self.wiping() { 0 } else { px(width + 2, dpi) },
                self.compare.as_ref().is_some_and(|b| !b.outside),
            );
            if !self.clip_wipe() {
                self.clear_clip();
                if let Some(b) = &mut self.compare {
                    b.wipe = false;
                }
                self.notify("Wipe unavailable. Using split view.");
                PostMessageW(self.hwnd, REPAINT, 0, 0);
            }
            if self.owned {
                self.engine
                    .send(Command::Resize(vw.max(1) as _, vh.max(1) as _));
            }
            if let Some(b) = &self.compare {
                b.engine
                    .send(Command::Resize(vw.max(1) as _, vh.max(1) as _));
            }
            let mut seen = [false; LAST_CONTROL + 1];
            let mut place = |id, x, y, w, h, enabled| {
                self.show(id, x, y, w, h, enabled);
                seen[id] = true;
            };
            if self.full.is_none() {
                let large = w >= 830;
                let mut right = w - 14;
                for (id, ww) in [
                    (MORE, 36),
                    (PREFERENCES, 36),
                    (LAB, if large { 112 } else { 36 }),
                    (QUEUE, if large { 94 } else { 36 }),
                    (OPEN, if large { 86 } else { 36 }),
                ] {
                    right -= ww;
                    place(
                        id,
                        right,
                        10,
                        ww,
                        36,
                        if id == LAB {
                            self.loaded && self.stream.is_none()
                        } else {
                            true
                        },
                    );
                    right -= 5;
                }

                if !pending {
                    self.welcome_buttons(view, top, height, &mut place);
                }
                if let Some((x, y, w, h, enabled)) = self.live_action_rect() {
                    place(REJOIN_LIVE, x, y, w, h, enabled);
                }
                let mid = w / 2;
                let yy = h - 36;
                let can = self.loaded;
                let prev = self.queue_neighbor(-1).is_some();
                let next = self.queue_neighbor(1).is_some();
                place(VOL, 16, yy - 18, 36, 36, true);
                if w >= 795 {
                    place(
                        CLOCK,
                        if w >= 880 { 154 } else { 116 },
                        yy - 18,
                        if w >= 1000 { 170 } else { 140 },
                        36,
                        can,
                    );
                }
                // One 6 DIP gap between transport buttons, and in the right group.
                place(PREV, mid - 113, yy - 19, 38, 38, prev);
                place(
                    BACK,
                    mid - 69,
                    yy - 19,
                    38,
                    38,
                    can && self.info.motion_video(),
                );
                place(
                    PLAY,
                    mid - 25,
                    yy - 25,
                    50,
                    50,
                    !self.dead && (!self.info.still || next),
                );
                place(
                    FORWARD,
                    mid + 31,
                    yy - 19,
                    38,
                    38,
                    can && self.info.motion_video(),
                );
                place(NEXT, mid + 75, yy - 19, 38, 38, next);
                place(REPEAT, mid + 119, yy - 19, 38, 38, can && !self.info.still);
                place(FULL, w - 54, yy - 19, 38, 38, can);
                place(SPEED, w - 120, yy - 17, 60, 34, can && !self.info.still);
                place(
                    SUB,
                    w - 164,
                    yy - 19,
                    38,
                    38,
                    can && self.info.motion_video(),
                );
                if w >= 742 {
                    place(AUDIO, w - 208, yy - 19, 38, 38, can && !self.info.still);
                }
                if dual {
                    place(STOP_COMPARE, view - 142, TOP + 4, 134, 30, true);
                    self.name(WIPE, if self.wiping() { "Split" } else { "Wipe" });
                    if view >= 550 {
                        place(
                            WIPE,
                            if view >= 800 { view - 392 } else { view - 218 },
                            TOP + 4,
                            71,
                            30,
                            true,
                        );
                    }
                    if view >= 800 {
                        place(OFFSET_MINUS, view - 316, TOP + 4, 82, 30, true);
                        place(OFFSET_PLUS, view - 229, TOP + 4, 82, 30, true);
                    }
                }
                self.last_fps_width = right;
            } else {
                self.place_hud(&mut place);
            }
            for id in BUTTONS
                .iter()
                .map(|a| a.0)
                .chain([SEARCH, LIST, TIME, ENTRY, NOTES, URL_FIELD])
            {
                if !tool::is_control(id)
                    && !matches!(id, SCENE_SKIP | SCENE_CONTINUE | SLEEP_BADGE)
                    && !seen[id]
                {
                    ShowWindow(self.ctrl(id), SW_HIDE);
                }
            }
            if !seen[CONTINUE] {
                self.name(CONTINUE, "Continue watching");
            }
            self.sync_labels();
            self.layout_hud_plate();
            self.layout_scene_cue();
            self.layout_sleep();
            self.sync_decode_view();
            self.repaint();
        }
    }
    pub(super) fn sync_labels(&self) {
        if self.moving {
            return;
        }
        let repeat = self.ctrl(REPEAT);
        unsafe {
            let active = GetWindowLongPtrW(repeat, GWLP_USERDATA) != 0;
            if active != self.repeat {
                SetWindowLongPtrW(repeat, GWLP_USERDATA, self.repeat as _);
                InvalidateRect(repeat, null(), 0);
            }
        }
        self.name(
            REPEAT,
            if self.repeat {
                "Repeat on  (R)"
            } else {
                "Repeat off  (R)"
            },
        );
        self.name(
            PLAY,
            if self.info.still {
                "Next picture  (Space)"
            } else if self.pair_playing() {
                "Pause both  (Space)"
            } else if self.compare.is_some() {
                "Play both  (Space)"
            } else if self.loaded && !self.state.paused && !self.state.eof {
                "Pause  (Space)"
            } else {
                "Play  (Space)"
            },
        );
        if self.drawer == Drawer::Lab {
            self.name(
                PAIR_PLAY,
                if self.pair_playing() {
                    "Pause both"
                } else {
                    "Play both"
                },
            );
            self.name(
                PAIR_VIEW,
                if self.wiping() {
                    "Split view"
                } else {
                    "Wipe view"
                },
            );
        }
        let sound = if self.state.muted {
            "Unmute  (M)".into()
        } else if self.state.volume > 100. {
            format!("Mute  (M)   ·   Boost {:.0}%", self.state.volume)
        } else {
            "Mute  (M)".into()
        };
        self.name(VOL, &sound);
        self.name(
            FULL,
            if self.full.is_some() {
                "Exit fullscreen  (Esc)"
            } else {
                "Fullscreen  (F)"
            },
        );
        self.name(SPEED, &format!("{}×", self.state.speed.max(0.25)));
        self.name(
            REJOIN_LIVE,
            if self.rejoining_live() {
                "Rejoining..."
            } else {
                "Rejoin live"
            },
        );
        let time = if let Some(Drag::Time(t)) = self.drag {
            t
        } else {
            self.state.position
        };
        let duration = self.state.duration;
        let lead = if self.full.is_some() && self.hud.remaining && duration > 0. {
            format!("-{}", stamp((duration - time).max(0.), false))
        } else {
            stamp(time, false)
        };
        let label = if self.rejoining_live() {
            "Connecting".into()
        } else if self.live_timeline() {
            self.live_time_label()
        } else {
            format!("{lead}  /  {}", stamp(duration, false))
        };
        self.name(
            CLOCK,
            if self.info.still {
                "Still image"
            } else {
                &label
            },
        );
    }
    pub(super) fn paint(&self, p: &Canvas, clip: RECT) {
        let (w, h) = (self.w, self.h);
        let (view, top, height) = self.view();
        p.fill(0, 0, w + 2, h + 2, BLACK);
        if self.mini {
            self.paint_mini(p, clip);
            return;
        }
        if self.full.is_some() {
            if self.wiping() {
                p.fill(self.seam() - 2, 0, 4, h, ACCENT);
            }
            return;
        }
        if clip.top < px(TOP, self.dpi) {
            p.fill(0, 0, w + 2, TOP, BG);
            p.fill(0, TOP - 1, w + 2, 1, LINE);
            p.logo(17, 15, 26, BG);
            p.label([50, 0, 36, TOP], "Fio", 19, 700, TEXT, LEFT);
            p.fill(93, 18, 1, 20, LINE);
            let title = if let Some(b) = &self.compare {
                format!(
                    "A: {}    /    B: {}",
                    self.queue.playing().map(title).unwrap_or_default(),
                    title(&b.path)
                )
            } else if self.stream.is_some() {
                "Network stream".into()
            } else {
                self.queue.playing().map(title).unwrap_or_else(|| {
                    if self.private {
                        "Private session".into()
                    } else {
                        "Cinema".into()
                    }
                })
            };
            let music = if self.info.cover && !self.info.music_title.is_empty() {
                Some(
                    [self.info.music_title.as_str(), self.info.artist.as_str()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("  ·  "),
                )
            } else {
                None
            };
            let txt = if self.job.is_some() {
                "Reading media…"
            } else if let Some(toast) = &self.toast {
                toast
            } else {
                music.as_deref().unwrap_or(&title)
            };
            p.label(
                [
                    112,
                    0,
                    self.sleep_title_limit(self.last_fps_width - 8) - 112,
                    TOP,
                ],
                txt,
                14,
                500,
                if self.toast.is_some() { ACCENT } else { MUTED },
                LEFT,
            );
        }
        if clip.top < px(h - FOOT, self.dpi) && clip.bottom > px(TOP, self.dpi) {
            if !self.loaded && !self.loading {
                let cy = self.welcome_center(top, height);
                let cx = view / 2;
                if height > 270 {
                    p.waveform(cx, cy - 75, view - 90);
                    p.logo(cx - 32, cy - 107, 64, BLACK);
                }
                let (hero, sub) = if let Some(error) = self.fail.as_ref() {
                    ("Unable to open", error.as_str())
                } else if self.dead {
                    ("Player unavailable", "Keep libmpv-2.dll beside the player.")
                } else {
                    (
                        "Drop media here",
                        "Open video, music, pictures or a local playlist.",
                    )
                };
                p.label([8, cy - 29, view - 16, 38], hero, 29, 600, TEXT, CENTER);
                p.label(
                    [12, cy + 13, view - 24, 25],
                    sub,
                    14,
                    400,
                    if self.fail.is_some() { CORAL } else { MUTED },
                    CENTER,
                );
                if let Some(r) = self.welcome_resume() {
                    p.label(
                        [24, cy + 139, view - 48, 20],
                        &title(&r.path),
                        12,
                        500,
                        MUTED,
                        CENTER,
                    );
                }
                if height > 370 && !self.welcome_recent() && !self.welcome_next() {
                    p.label(
                        [
                            8,
                            cy + if self.show_demo() { 142 } else { 115 },
                            view - 16,
                            26,
                        ],
                        "Ctrl + O   Open       ·       Q   Queue       ·       ?   Shortcuts",
                        13,
                        400,
                        MUTED,
                        CENTER,
                    );
                }
            } else if self.loaded && self.info.width == 0 {
                let cy = top + height / 2;
                let cx = view / 2;
                if height >= 280 {
                    p.waveform(cx, cy - 84, (view - 70).min(400));
                    p.logo(cx - 21, cy - 104, 42, BLACK);
                }
                p.mono(
                    [16, cy - 50, view - 32, 20],
                    "A U D I O",
                    11,
                    ACCENT,
                    CENTER,
                );
                p.label(
                    [24, cy - 22, view - 48, 34],
                    &if self.info.music_title.is_empty() {
                        self.queue.playing().map(title).unwrap_or_default()
                    } else {
                        self.info.music_title.clone()
                    },
                    24,
                    600,
                    TEXT,
                    CENTER,
                );
                let detail = [self.info.artist.as_str(), self.info.album.as_str()]
                    .into_iter()
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                let desc = if self.info.audio_hz > 0 {
                    format!(
                        "{}  ·  {} kHz  ·  {} ch",
                        self.info.audio.to_uppercase(),
                        format!("{:.3}", self.info.audio_hz as f64 / 1000.)
                            .trim_end_matches('0')
                            .trim_end_matches('.'),
                        self.info.audio_channels
                    )
                } else {
                    self.info.audio.to_uppercase()
                };
                p.label(
                    [16, cy + 17, view - 32, 24],
                    &if detail.is_empty() {
                        desc.clone()
                    } else {
                        detail.clone()
                    },
                    14,
                    500,
                    MUTED,
                    CENTER,
                );
                if !detail.is_empty() {
                    p.mono([16, cy + 48, view - 32, 20], &desc, 12, 0x8293a8, CENTER);
                }
            }
            if let Some(b) = &self.compare {
                p.fill(0, TOP, view, 38, BG);
                if b.wipe {
                    p.fill(self.seam() - 2, top, 4, height, ACCENT);
                } else {
                    p.fill((view - 2) / 2, top, 2, height, LINE);
                }
                let prefix = format!("A   {}", stamp(self.state.position, true));
                let t = b.last.unwrap_or(0.);
                let label = if b.outside {
                    "Out of range".into()
                } else if !b.loaded || b.requested.is_some() {
                    "Aligning…".into()
                } else if self.pair_playing() {
                    "Linked".into()
                } else if (t - b.state.position).abs() > 0.001 {
                    format!("Δ {:+.0} ms", (b.state.position - t) * 1000.)
                } else {
                    "Aligned".into()
                };
                p.mono([12, TOP, 119, 38], &prefix, 13, ACCENT, LEFT);
                let space = if view >= 800 {
                    view - 536
                } else if view >= 550 {
                    view - 364
                } else {
                    view - 288
                };
                p.mono(
                    [132, TOP, space, 38],
                    &format!(
                        "B   {}   {}   {:+.0} ms",
                        stamp(b.state.position, true),
                        label,
                        b.offset * 1000.
                    ),
                    13,
                    if matches!(label.as_str(), "Aligned" | "Linked") {
                        ACCENT
                    } else {
                        CORAL
                    },
                    LEFT,
                );
            }
        }
        if clip.bottom >= px(h - FOOT, self.dpi) {
            p.fill(0, h - FOOT, w + 2, FOOT + 2, BG);
            let (x, y, len) = self.timeline();
            p.fill(0, h - FOOT, w + 2, 1, LINE);
            let progress = match self.drag {
                Some(Drag::Time(t)) => t,
                _ => self.state.position,
            };
            let duration = self.state.duration;
            self.paint_timeline(p, (x, y, len), w);
            let (x, y, len) = self.volume();
            self.paint_volume(p, (x, y, len));
            if w < 795 {
                let here = stamp(progress, false);
                let end = stamp(duration, false);
                let width = w / 2 - x - len - 126;
                let label = format!("{here} / {end}");
                let compact = if self.rejoining_live() {
                    String::new()
                } else if self.live_timeline() {
                    if width >= 90 {
                        self.live_time_label()
                    } else {
                        stamp(self.live_clock.played(), false)
                    }
                } else if width < (label.len() as i32) * 7 {
                    here
                } else {
                    label
                };
                p.mono([x + len + 8, y - 17, width, 34], &compact, 12, MUTED, LEFT);
            }
        }
    }
}

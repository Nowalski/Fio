//! Compact audio is a window presentation, not a second playback session.
//! The queue, engine, position, loop and metadata survive every layout change.
use super::*;

pub(super) const PREF_ROWS: [(usize, &str); 8] = [
    (PREF_COMPACT, "Compact audio window"),
    (PREF_DARK, "Dark menus"),
    (PREF_NEXT, "Play next automatically"),
    (PREF_HW, "Hardware decoding"),
    (PREF_AUTO_INTRO, "Find intros automatically"),
    (PREF_HISTORY, "Remember recent files"),
    (PREF_RESUME, "Resume from saved time"),
    (PREF_CLEAR, "Clear recent files"),
];
const MINI_WINDOW: (i32, i32) = (512, 264);

fn fit_to_work(current: RECT, area: RECT, size: (i32, i32)) -> (i32, i32, i32, i32) {
    let w = size.0.clamp(1, (area.right - area.left).max(1));
    let h = size.1.clamp(1, (area.bottom - area.top).max(1));
    let x = current
        .left
        .clamp(area.left, (area.right - w).max(area.left));
    let y = current.top.clamp(area.top, (area.bottom - h).max(area.top));
    (x, y, w, h)
}

impl App {
    pub(super) fn sync_mode(&mut self) {
        // A modeless tool never changes whether the audio player is compact.
        // Do not resize a window the user explicitly maximized/minimized.
        if self.closing || self.loading || self.moving || self.full.is_some() {
            return;
        }
        let audio = self.loaded && self.info.audio_only();
        let want = audio && self.settings.compact_audio;
        unsafe {
            let minimized = IsIconic(self.hwnd) != 0;
            if IsZoomed(self.hwnd) != 0 || minimized {
                // Preserve the user's maximize/minimize choice, not the old
                // audio chrome. A queued video still needs its visible host.
                if self.mini && !want {
                    self.mini = false;
                    self.expand_on_restore = true;
                    RemovePropW(self.hwnd, w!("FioMini"));
                    if !minimized {
                        self.layout();
                    }
                }
                return;
            }
            let pending = std::mem::take(&mut self.expand_on_restore);
            let restoring = pending && !want;
            if self.mini == want && !restoring {
                return;
            }
            let mut old = RECT::default();
            if GetWindowRect(self.hwnd, &mut old) == 0 {
                return;
            }
            let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut region = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut region) == 0 {
                return;
            }
            let dpi = GetDpiForWindow(self.hwnd).max(96) as i32;
            let saved = (dp(old.right - old.left, dpi), dp(old.bottom - old.top, dpi));
            let size = if want {
                // Restored from maximized, `saved` is still the music size.
                if !pending {
                    self.expanded_size = Some(saved);
                }
                self.mini_size.unwrap_or(MINI_WINDOW)
            } else {
                if !restoring {
                    self.mini_size = Some((saved.0.max(438), saved.1.max(249)));
                }
                self.expanded_size.unwrap_or((1180, 775))
            };
            self.mini = want;
            if want {
                SetPropW(self.hwnd, w!("FioMini"), 1 as _);
            } else {
                RemovePropW(self.hwnd, w!("FioMini"));
            }
            let (x, y, w, h) = fit_to_work(old, region.rcWork, (px(size.0, dpi), px(size.1, dpi)));
            SetWindowPos(
                self.hwnd,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            self.layout();
        }
    }
    /// Video waits while Fio is minimized (audio-only files play on).
    pub(super) fn pause_for_minimize(&mut self) {
        if self.settings.pause_minimized
            && self.loaded
            && !self.state.paused
            && self.info.has_video
            && !self.info.still
            && self.compare.is_none()
        {
            self.set("pause", "yes");
            self.paused_for_minimize = true;
        }
    }

    pub(super) fn resume_after_minimize(&mut self) {
        if std::mem::take(&mut self.paused_for_minimize) && self.loaded {
            self.set("pause", "no");
        }
    }

    pub(super) fn preference(&mut self, id: usize) {
        match id {
            PREF_COMPACT => self.settings.compact_audio = !self.settings.compact_audio,
            PREF_DARK => self.settings.dark_menus = !self.settings.dark_menus,
            PREF_NEXT => self.settings.auto_next = !self.settings.auto_next,
            PREF_HW => {
                // Decoding follows the setting read at startup.
                self.settings.hardware = !self.settings.hardware;
                self.notify("Hardware decoding changes apply the next time Fio starts. Live decode switches now.");
            }
            PREF_AUTO_INTRO if !self.private => self.toggle_automatic_intro(),
            PREF_SKIP_INTROS => self.settings.skip_intros = !self.settings.skip_intros,
            PREF_SKIP_CREDITS => self.settings.skip_credits = !self.settings.skip_credits,
            PREF_PREVIEWS => {
                self.settings.timeline_previews = !self.settings.timeline_previews;
                self.preview_cancel(true);
            }
            PREF_PAUSE_MIN => self.settings.pause_minimized = !self.settings.pause_minimized,
            PREF_SEEK_STEP => self.settings.long_seek = !self.settings.long_seek,
            PREF_HISTORY if !self.private => {
                self.settings.history = !self.settings.history;
                if !self.settings.history {
                    self.settings.clear_recent();
                    self.resume_preloaded = None;
                    self.skip_current_history = true;
                }
            }
            PREF_RESUME if !self.private && self.settings.history => {
                self.settings.resume = !self.settings.resume;
                if !self.settings.resume {
                    self.resume_preloaded = None;
                }
            }
            PREF_CLEAR if !self.private => {
                self.settings.clear_recent();
                self.resume_preloaded = None;
                self.skip_current_history = true;
                self.notify("Recent files cleared.");
            }
            _ => return,
        }
        if !self.private {
            self.settings.volume = self.state.volume.clamp(0., 100.);
            if self.settings.write().is_err() {
                self.notify("Couldn't save preferences.");
            }
        }
        self.sync_mode();
        self.layout();
    }
    /// Dialogue boost applies at once and, outside private windows, is
    /// remembered for the next session.
    pub(super) fn toggle_dialogue(&mut self) {
        let on = !self.settings.dialogue_boost;
        self.settings.dialogue_boost = on;
        let args = crate::dialogue::command(on);
        self.cmd(&args.iter().map(String::as_str).collect::<Vec<_>>());
        if !self.private {
            self.settings.volume = self.state.volume.clamp(0., 100.);
            if self.settings.write().is_err() {
                self.notify("Couldn't save preferences.");
            }
        }
        self.notify(crate::dialogue::label(on));
        self.layout();
    }
    /// Uses the volume tags music files carry; files without them, and
    /// video, stay as they are.
    pub(super) fn toggle_replay_gain(&mut self) {
        let on = !self.settings.replay_gain;
        self.settings.replay_gain = on;
        self.set("replaygain", crate::dialogue::replay_gain(on));
        if !self.private && self.settings.write().is_err() {
            self.notify("Changed for this session. Couldn't save preferences.");
        } else {
            self.notify(crate::dialogue::replay_gain_label(on));
        }
    }
    pub(super) fn toggle_stereo(&mut self) {
        let on = !self.settings.stereo_mix;
        self.settings.stereo_mix = on;
        self.set("audio-channels", crate::dialogue::stereo(on));
        if !self.private && self.settings.write().is_err() {
            self.notify("Changed for this session. Couldn't save preferences.");
        } else {
            self.notify(crate::dialogue::stereo_label(on));
        }
    }
    pub(super) fn pref_value(&self, id: usize) -> bool {
        match id {
            SCOPE_QUAD..=SCOPE_HIST => self.scopes.mode == id,
            PREF_COMPACT => self.settings.compact_audio,
            TAB_PICTURE => self.drawer == Drawer::Picture,
            PREF_SKIP_INTROS => self.settings.skip_intros,
            PREF_SKIP_CREDITS => self.settings.skip_credits,
            PREF_PREVIEWS => self.settings.timeline_previews,
            PREF_PAUSE_MIN => self.settings.pause_minimized,
            PREF_SEEK_STEP => self.settings.long_seek,
            DECODE_GPU => self.effective_hwdec(),
            DECODE_CPU => !self.effective_hwdec(),
            TAB_SOUND => self.drawer == Drawer::Sound,
            TAB_CAPTIONS => self.drawer == Drawer::Captions,
            PREF_DARK => self.settings.dark_menus,
            PREF_NEXT => self.settings.auto_next,
            QUEUE_REPEAT => self.queue_repeat,
            QUEUE_SHUFFLE => self.queue.shuffled(),
            ABOUT_LICENSE => self.legal_tab == legal::Tab::Fio,
            ABOUT_NOTICES => self.legal_tab == legal::Tab::Notices,
            PREF_HW => self.settings.hardware,
            PREF_AUTO_INTRO => self.settings.automatic_intros && !self.private,
            SOUND_DIALOGUE => self.settings.dialogue_boost,
            PREF_HISTORY => self.settings.history,
            PREF_RESUME => self.settings.history && self.settings.resume,
            FRAME_ORIGINAL => self.effective_shape() == presentation::Shape::Original,
            FRAME_CLASSIC => self.effective_shape() == presentation::Shape::Classic,
            FRAME_WIDE => self.effective_shape() == presentation::Shape::Wide,
            FRAME_SCOPE => self.effective_shape() == presentation::Shape::Scope,
            FRAME_SQUARE => self.effective_shape() == presentation::Shape::Square,
            PICTURE_ORIGINAL => !self.picture_effect().cinema,
            PICTURE_CINEMA => self.picture_effect().cinema,
            UPDATE_TRACK_STABLE => self.settings.update_channel == crate::update::Channel::Stable,
            UPDATE_TRACK_NIGHTLY => self.settings.update_channel == crate::update::Channel::Nightly,
            _ => false,
        }
    }
    pub(super) fn mini_cover(&self) -> (i32, i32, i32) {
        (16, 55, (self.h - 134).clamp(50, 74))
    }
    pub(super) fn layout_mini(&mut self) {
        // The very same video window shows attached artwork. No separate
        // decoder, popup or picture copy is required.
        unsafe {
            let (x, y, size) = self.mini_cover();
            let a = rect(self.dpi, x, y, size, size);
            if self.loaded && self.info.cover && self.info.width > 0 {
                SetWindowPos(
                    self.video,
                    null_mut(),
                    a.left,
                    a.top,
                    a.right - a.left,
                    a.bottom - a.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                if self.owned {
                    self.engine.send(Command::Resize(
                        (a.right - a.left) as u32,
                        (a.bottom - a.top) as u32,
                    ));
                }
            } else {
                ShowWindow(self.video, SW_HIDE);
            }
            ShowWindow(self.video_b, SW_HIDE);
            let w = self.w;
            let h = self.h;
            let m = w / 2 - 15;
            let can = self.loaded;
            let shown = [
                (MORE, w - 49, 7, 35, 34, true),
                (PREFERENCES, w - 88, 7, 35, 34, true),
                (QUEUE, w - 127, 7, 35, 34, true),
                (OPEN, w - 166, 7, 35, 34, !self.dead),
                (VOL, 12, h - 48, 35, 34, true),
                (CLOCK, w - 113, h - 48, 101, 34, can),
                (
                    PREV,
                    m - 64,
                    h - 49,
                    35,
                    36,
                    self.queue_neighbor(-1).is_some(),
                ),
                (PLAY, m - 22, h - 52, 44, 44, !self.dead),
                (
                    NEXT,
                    m + 28,
                    h - 49,
                    33,
                    36,
                    self.queue_neighbor(1).is_some(),
                ),
                (REPEAT, m + 65, h - 49, 34, 36, can),
            ];
            for (id, x, y, cw, ch, enabled) in shown {
                self.show(id, x, y, cw, ch, enabled);
            }
            let live_action = self.live_action_rect();
            if let Some((x, y, w, h, enabled)) = live_action {
                self.show(REJOIN_LIVE, x, y, w, h, enabled);
            }
            for id in OPEN..=LAST_BUTTON {
                if !tool::is_control(id)
                    && !(id == REJOIN_LIVE && live_action.is_some())
                    && !shown.iter().any(|item| item.0 == id)
                {
                    ShowWindow(self.ctrl(id), SW_HIDE);
                }
            }
        }
        self.layout_sleep();
        self.sync_labels();
        self.repaint();
    }
    pub(super) fn paint_mini(&self, p: &Canvas, clip: RECT) {
        let (w, h) = (self.w, self.h);
        if clip.top < px(47, self.dpi) {
            p.fill(0, 0, w + 2, 47, BG);
            p.fill(0, 46, w + 2, 1, LINE);
            p.logo(15, 11, 25, BG);
            p.label([48, 0, 40, 47], "Fio", 19, 700, TEXT, LEFT);
            // Stop before the sleep badge; show a pending notice here too.
            let width = (self.sleep_title_limit(w - 172) - 91).max(60);
            p.label(
                [91, 0, width, 47],
                self.toast.as_deref().unwrap_or("Mini player"),
                12,
                500,
                if self.toast.is_some() { ACCENT } else { MUTED },
                LEFT,
            );
        }
        if clip.top < px(h - 90, self.dpi) && clip.bottom > px(47, self.dpi) {
            let (x, y, size) = self.mini_cover();
            if !self.info.cover {
                p.fill(x, y, size, size, 0x172931);
                let logo = (size / 2).max(24);
                p.logo(x + (size - logo) / 2, y + (size - logo) / 2, logo, 0x172931);
            }
            let left = x + size + 15;
            let width = w - left - 15;
            let media = self.queue.playing().map(title).unwrap_or_else(|| {
                if self.stream.is_some() {
                    "Network audio".into()
                } else {
                    String::new()
                }
            });
            let name = if self.info.music_title.is_empty() {
                &media
            } else {
                &self.info.music_title
            };
            let info = [self.info.artist.as_str(), self.info.album.as_str()]
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join("  ·  ");
            let info = if info.is_empty() {
                if self.loading {
                    "Opening media…".into()
                } else if self.info.audio.is_empty() {
                    if self.stream.is_some() {
                        "Network audio"
                    } else {
                        "Local audio"
                    }
                    .into()
                } else {
                    let route = if self.stream.is_some() {
                        "Network audio"
                    } else {
                        "Local audio"
                    };
                    format!("{route}  ·  {}", self.info.audio.to_uppercase())
                }
            } else {
                info
            };
            p.eyebrow(
                [left, y + 1, width, 17],
                if self.state.paused {
                    "Paused"
                } else {
                    "Now playing"
                },
                ACCENT,
                LEFT,
            );
            p.label([left, y + 19, width, 28], name, 19, 700, TEXT, LEFT);
            p.label([left, y + 45, width, 19], &info, 12, 400, MUTED, LEFT);
        }
        if clip.bottom >= px(h - 90, self.dpi) {
            p.fill(0, h - 90, w + 2, 92, BG);
            p.fill(0, h - 90, w + 2, 1, LINE);
            let (tx, ty, tw) = self.timeline();
            self.paint_timeline(p, (tx, ty, tw), w);
            self.paint_volume(p, self.volume());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mini_work_area_clamp_and_negative_monitors() {
        let old = RECT {
            left: -40,
            top: 750,
            right: 400,
            bottom: 950,
        };
        let area = RECT {
            left: -1200,
            top: 0,
            right: 0,
            bottom: 900,
        };
        assert_eq!(fit_to_work(old, area, (512, 264)), (-512, 636, 512, 264));
        assert_eq!(fit_to_work(old, area, (1800, 1100)), (-1200, 0, 1200, 900));
    }
}

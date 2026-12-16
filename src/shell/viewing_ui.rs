//! Clip-scoped annotations and in-picture navigation. No video inference,
//! media uploads, background scanning or blanket content promises.
use super::*;
use crate::viewing::{self, Bookmark, Kind, Range, Warnings};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
struct Cue {
    range: Range,
    from_chapter: bool,
}
#[derive(Default)]
pub(super) struct Viewing {
    ranges: Vec<Range>,
    reading: Option<(viewing::BookFile, Vec<Bookmark>)>,
    level: Warnings,
    cue: Option<Cue>,
    dismissal: Option<Range>,
    skipping: Option<(Range, Instant)>,
}
impl App {
    pub(super) fn local_viewing(&self) -> bool {
        self.loaded
            && !self.loading
            && self.fail.is_none()
            && self.stream.is_none()
            && self.info.motion_video()
            && self.compare.is_none()
            && self.timeline_enabled()
    }

    pub(super) fn purge_viewing(&mut self) {
        self.viewing = Default::default();
        self.layout_scene_cue();
    }

    pub(super) fn refresh_bookmarks(&mut self) {
        if self.private || !self.local_viewing() {
            self.viewing.reading = None;
            return;
        }
        self.viewing.reading = self
            .queue
            .playing()
            .and_then(viewing::BookFile::for_media)
            .map(|key| {
                let items = key.read().unwrap_or_default();
                (key, items)
            });
    }

    pub(super) fn bookmarks(&self) -> &[Bookmark] {
        self.viewing
            .reading
            .as_ref()
            .map_or(&[], |(_, items)| items.as_slice())
    }

    pub(super) fn bookmark_now(&mut self, at: f64) {
        if self.private || !self.local_viewing() || !at.is_finite() {
            if self.private {
                self.notify("Bookmarks are not saved in private playback.");
            }
            return;
        }
        let Some(key) = self.queue.playing().and_then(viewing::BookFile::for_media) else {
            self.notify("This video's file identity is unavailable.");
            return;
        };
        let millis = (at.clamp(0., (self.state.duration - 0.001).max(0.)) * 1000.).round() as u64;
        let label = format!("Bookmark at {}", stamp(millis as f64 / 1000., true));
        match key.change(|items| {
            if items.len() < viewing::MAX_BOOKMARKS
                && let Err(i) = items.binary_search_by_key(&millis, |b| b.millis)
            {
                items.insert(i, Bookmark { millis, label });
            }
        }) {
            Ok(items) => {
                let saved = items.iter().any(|b| b.millis == millis);
                self.viewing.reading = Some((key, items));
                self.notify(if saved {
                    "Bookmark saved for this video."
                } else {
                    "This video already has 48 bookmarks. Remove one first."
                });
            }
            Err(_) => self.notify("Couldn't save this bookmark. Try again."),
        }
    }

    pub(super) fn bookmark_go(&mut self, item: usize, remove: bool) {
        if !self.local_viewing() || self.private {
            return;
        }
        let Some((key, list)) = &self.viewing.reading else {
            return;
        };
        let Some(b) = list.get(item) else { return };
        if self
            .queue
            .playing()
            .and_then(viewing::BookFile::for_media)
            .as_ref()
            != Some(key)
        {
            self.viewing.reading = None;
            self.notify("This file changed. Reopen it before using bookmarks.");
            return;
        }
        let at = b.at();
        if !remove {
            self.seek(at);
            return;
        }
        let millis = b.millis;
        match key.change(|items| items.retain(|x| x.millis != millis)) {
            Ok(next) => {
                self.viewing.reading = Some((key.clone(), next));
                self.notify("Bookmark removed.");
            }
            Err(_) => self.notify("Couldn't remove this bookmark. Try again."),
        }
    }

    pub(super) fn load_scene_ranges(&mut self, file: &Path) {
        if !self.local_viewing() {
            return;
        }
        if !crate::media::path_in_scope(file) {
            self.notify("Choose a local Fio scene marker file.");
            return;
        }
        match viewing::read_ranges(file, self.state.duration) {
            Ok(ranges) => {
                let n = ranges.len();
                self.viewing.ranges = ranges;
                self.viewing.skipping = None;
                self.viewing.dismissal = None;
                self.notify(format!(
                    "Loaded {n} local scene markers. Warnings: {}.",
                    self.warning_mode_name()
                ));
                self.update_scene_cue();
            }
            Err(why) => self.notify(why),
        }
    }

    pub(super) fn has_scene_ranges(&self) -> bool {
        !self.viewing.ranges.is_empty()
    }

    pub(super) fn unload_scene_ranges(&mut self) {
        self.viewing.ranges.clear();
        self.viewing.level = Warnings::Off;
        self.viewing.skipping = None;
        self.viewing.dismissal = None;
        self.update_scene_cue();
        self.notify("Local marker file unloaded.");
    }

    pub(super) fn warning_mode(&self) -> Warnings {
        self.viewing.level
    }
    fn warning_mode_name(&self) -> &'static str {
        match self.viewing.level {
            Warnings::Off => "off",
            Warnings::Ask => "show a warning",
            Warnings::Skip => "skip marked ranges",
        }
    }

    pub(super) fn set_warning(&mut self, mode: Warnings) {
        if !self.local_viewing() || !self.has_scene_ranges() {
            return;
        }
        self.viewing.level = mode;
        self.viewing.skipping = None;
        self.viewing.dismissal = None;
        self.preview_cancel(false);
        self.update_scene_cue();
        self.notify(format!(
            "Scene warnings: {}. Only imported ranges are used.",
            self.warning_mode_name()
        ));
    }

    pub(super) fn warned_position(&self, at: f64) -> Option<f64> {
        let mode = self.viewing.level;
        if mode == Warnings::Off || !self.local_viewing() {
            return None;
        }
        self.viewing
            .ranges
            .iter()
            .find(|r| r.kind == Kind::Warning && (r.start..r.end).contains(&at))
            .map(|r| r.end + 0.028)
    }

    pub(super) fn protect_seek(&self, at: f64) -> f64 {
        if self.viewing.level == Warnings::Skip {
            self.warned_position(at).unwrap_or(at)
        } else {
            at
        }
    }

    pub(super) fn update_scene_cue(&mut self) {
        let active = self.local_viewing() && !self.state.eof && !self.state.seeking;
        let at = self.state.position;
        if let Some((range, start)) = &self.viewing.skipping {
            if !active || (at >= range.start - 6.0 && at < range.end - 0.02) {
                if start.elapsed() < Duration::from_secs(4) {
                    return;
                }
                self.viewing.level = Warnings::Ask;
                self.notify("Couldn't skip this range automatically. Use Skip scene or pause.");
            }
            self.viewing.skipping = None;
        }
        if self
            .viewing
            .dismissal
            .as_ref()
            .is_some_and(|r| at < r.start - 6.0 || at >= r.end)
        {
            self.viewing.dismissal = None;
        }
        let mut cue = None;
        if active {
            let warning = (self.viewing.level != Warnings::Off)
                .then(|| {
                    self.viewing.ranges.iter().find(|r| {
                        r.kind == Kind::Warning
                            && self.viewing.dismissal.as_ref() != Some(r)
                            && at < r.end
                            && at >= r.start - 4.0
                    })
                })
                .flatten();
            if let Some(r) = warning {
                let lead = (self.state.speed.max(1.) * 0.35).clamp(0.35, 1.4);
                let will_pass = if self.state.paused {
                    at >= r.start
                } else {
                    at >= r.start - lead
                };
                if self.viewing.level == Warnings::Skip && will_pass {
                    self.skip_scene_range(r.clone(), false);
                    return;
                }
                cue = Some(Cue {
                    range: r.clone(),
                    from_chapter: false,
                });
            } else if let Some(r) = self
                .viewing
                .ranges
                .iter()
                .find(|r| r.kind == Kind::Intro && (r.start..r.end).contains(&at))
            {
                cue = Some(Cue {
                    range: r.clone(),
                    from_chapter: false,
                });
            } else if let Some(r) = viewing::chapter_intro(&self.info.chapters, self.state.duration)
                && (r.start..r.end).contains(&at)
            {
                cue = Some(Cue {
                    range: r,
                    from_chapter: true,
                });
            }
        }
        if cue != self.viewing.cue {
            self.viewing.cue = cue;
            self.layout_scene_cue();
        }
    }

    pub(super) fn select_scene_cue(&mut self, skip: bool) {
        if !self.local_viewing() {
            return;
        }
        if let Some(cue) = self.viewing.cue.clone() {
            if skip {
                self.skip_scene_range(cue.range, cue.from_chapter);
            } else if cue.range.kind == Kind::Warning {
                self.viewing.dismissal = Some(cue.range);
                self.update_scene_cue();
            }
        }
    }

    fn skip_scene_range(&mut self, range: Range, from_chapter: bool) {
        let to = range.end + if from_chapter { 0. } else { 0.028 };
        self.viewing.skipping = Some((range.clone(), Instant::now()));
        self.viewing.cue = None;
        self.layout_scene_cue();
        self.seek(to);
        self.notify(if range.kind == Kind::Intro {
            "Skipped the marked intro."
        } else {
            "Skipped the marked scene."
        });
    }

    pub(super) fn layout_scene_cue(&self) {
        unsafe {
            let skip = self.ctrl(SCENE_SKIP);
            let dismiss = self.ctrl(SCENE_CONTINUE);
            if skip.is_null() || dismiss.is_null() {
                return;
            }
            let visible = self.local_viewing() && !self.state.eof && !self.mini && !self.closing;
            if let Some(cue) = self.viewing.cue.as_ref().filter(|_| visible) {
                let warning = cue.range.kind == Kind::Warning;
                let (left, top, width, _) = self.picture_frame();
                let total = (width - 24).clamp(150, if warning { 482 } else { 224 });
                let x = (left + width - total - 12).max(8);
                let y = top + 16;
                let action = if warning {
                    format!("Warning: {}  ·  Skip scene", cue.range.label)
                } else {
                    format!("Skip intro     {}", stamp(cue.range.end, false))
                };
                let more = if warning && self.viewing.level == Warnings::Ask && total >= 260 {
                    87
                } else {
                    0
                };
                if text(skip) != action {
                    self.name(SCENE_SKIP, &action);
                }
                self.show(
                    SCENE_SKIP,
                    x,
                    y,
                    total - more - if more > 0 { 6 } else { 0 },
                    46,
                    true,
                );
                if more > 0 {
                    self.show(SCENE_CONTINUE, x + total - more, y, more, 46, true);
                } else {
                    ShowWindow(dismiss, SW_HIDE);
                }
                for ctrl in [skip, dismiss] {
                    if IsWindowVisible(ctrl) != 0 {
                        let mut client = RECT::default();
                        GetClientRect(ctrl, &mut client);
                        let radius = px(17, self.dpi);
                        let clip = CreateRoundRectRgn(
                            0,
                            0,
                            client.right + 1,
                            client.bottom + 1,
                            radius,
                            radius,
                        );
                        if !clip.is_null() && SetWindowRgn(ctrl, clip, 1) == 0 {
                            DeleteObject(clip);
                        }
                        SetWindowPos(
                            ctrl,
                            HWND_TOP,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            } else if IsWindowVisible(skip) != 0 || IsWindowVisible(dismiss) != 0 {
                if matches!(GetFocus(), h if h == skip || h == dismiss) {
                    SetFocus(self.hwnd);
                }
                ShowWindow(skip, SW_HIDE);
                ShowWindow(dismiss, SW_HIDE);
            }
        }
    }
}

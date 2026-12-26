//! Search a local sidecar or selected embedded text track and jump to a line.
//! Nothing is uploaded, stored or looked up online.
use super::*;
use crate::subtitle_cues::{self, Cue, Source};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const READY: u32 = WM_APP + 50;

struct Loader {
    source: Source,
    cancel: Arc<AtomicBool>,
    done: mpsc::Receiver<Result<(Vec<Cue>, String), &'static str>>,
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Cues {
    source: Option<Source>,
    label: String,
    lines: Vec<Cue>,
    matches: Vec<usize>,
    query: String,
    active: Option<usize>,
    row_timing: Option<CueTiming>,
    loader: Option<Loader>,
    note: Option<(&'static str, bool)>,
}

#[derive(Clone, Copy, PartialEq)]
struct CueTiming {
    speed: f64,
    delay: f64,
    span: Option<f64>,
}

impl CueTiming {
    fn new(speed: f64, delay: f64, span: Option<f64>) -> Self {
        Self {
            speed: if speed.is_finite() && speed > 0.1 {
                speed
            } else {
                1.
            },
            delay: if delay.is_finite() { delay } else { 0. },
            span,
        }
    }
    fn displayed(self, start: f64) -> f64 {
        // Match seek_to's last valid target for a line shifted past EOF.
        let at = (start * self.speed + self.delay).max(0.);
        self.span
            .map_or(at, |duration| at.min((duration - 0.001).max(0.)))
    }
    fn source(self, position: f64) -> f64 {
        (position - self.delay) / self.speed
    }
}

#[test]
fn subtitle_row_times_match_jumps_and_active_cues() {
    let timing = CueTiming::new(1.25, 0.1, Some(9.));
    assert_eq!(stamp(timing.displayed(4.), true), "00:05.100");
    assert!((timing.source(5.1) - 4.).abs() < 1e-9);
    assert_eq!(stamp(timing.displayed(8.), true), "00:08.999");
    assert_eq!(CueTiming::new(1., -2., None).displayed(1.), 0.);
    assert_eq!(
        CueTiming::new(f64::NAN, f64::INFINITY, None).displayed(1.),
        1.
    );
}

impl App {
    fn cue_timing(&self) -> CueTiming {
        CueTiming::new(self.state.sub_speed, self.state.delay, self.seek_span())
    }

    pub(super) fn cue_stamp(&self, start: f64) -> String {
        stamp(self.cue_timing().displayed(start), true)
    }

    pub(super) fn cues_forget(&mut self) {
        let query = std::mem::take(&mut self.cues.query);
        self.cues = Cues {
            query,
            ..Default::default()
        };
        self.cue_refresh_list();
    }

    /// The user is (re)loading a subtitle file, possibly an edited copy at
    /// the same path: read it again on the next sync.
    pub(super) fn cue_expect_reload(&mut self) {
        self.cues.loader = None;
        self.cues.source = None;
    }
    pub(super) fn cue_cancel_load(&mut self) {
        if self.cues.loader.take().is_some() {
            self.cues.source = None;
        }
    }

    /// Follow the selected subtitle track. Reads a file only when it changed.
    pub(super) fn cue_sync_source(&mut self) {
        if self.drawer != Drawer::Transcript {
            return;
        }
        let tracks: Vec<_> = self
            .info
            .subs
            .iter()
            .map(|t| subtitle_cues::TrackRef {
                selected: t.selected,
                text: t.text_subtitle,
                external: t.external.as_deref(),
                embedded: t.embedded,
            })
            .collect();
        let video = self
            .queue
            .playing()
            .filter(|_| self.loaded && self.stream.is_none());
        match subtitle_cues::pick_source(&tracks, video) {
            Ok(source) => {
                if self.cues.source.as_ref() != Some(&source) {
                    self.cue_load(source);
                } else {
                    self.cue_follow();
                }
            }
            Err(why) => {
                self.cues.loader = None;
                self.cues.source = None;
                self.cues.lines.clear();
                self.cues.matches.clear();
                self.cues.active = None;
                self.cues.label.clear();
                self.cues.note = Some((why, false));
                self.cue_refresh_list();
            }
        }
        self.layout_tool();
    }

    fn cue_load(&mut self, source: Source) {
        let (send, done) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let file = source.clone();
        let owner = self.hwnd as usize;
        let lang = self.settings.sub_lang;
        let started = std::thread::Builder::new()
            .name("fio-subtitle-text".into())
            .spawn(move || {
                let result = file.load(lang, &stop);
                if send.try_send(result).is_ok() {
                    unsafe {
                        PostMessageW(owner as HWND, READY, 0, 0);
                    }
                }
            });
        self.cues.label = source.label.clone();
        self.cues.source = Some(source.clone());
        self.cues.lines.clear();
        self.cues.matches.clear();
        self.cues.active = None;
        if started.is_ok() {
            self.cues.loader = Some(Loader {
                source,
                cancel,
                done,
            });
            self.cues.note = Some(("Reading subtitle lines…", false));
        } else {
            self.cues.loader = None;
            self.cues.source = None;
            self.cues.note = Some(("Couldn't start subtitle search. Try again.", true));
        }
        self.cue_refresh_list();
    }

    pub(super) fn cue_loaded(&mut self) {
        let Some(loader) = &self.cues.loader else {
            return;
        };
        let result = match loader.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Couldn't read this subtitle file."),
        };
        if self.cues.source.as_ref() != Some(&loader.source) {
            self.cues.loader = None;
            return;
        }
        self.cues.loader = None;
        match result {
            Ok((lines, label)) => {
                self.cues.label = label;
                self.cues.lines = lines;
                self.cues.note = None;
            }
            Err(why) => {
                self.cues.lines.clear();
                self.cues.note = Some((why, true));
            }
        }
        self.cues.active = subtitle_cues::active(
            &self.cues.lines,
            self.cue_timing().source(self.state.position),
        );
        self.cue_apply_query();
        self.layout_tool();
        // If focus fell back to the panel itself, return it to the field.
        if self.drawer == Drawer::Transcript && unsafe { GetFocus() } == self.tool.hwnd {
            unsafe { SetFocus(self.ctrl(CUE_QUERY)) };
        }
    }

    pub(super) fn cue_filter(&mut self) {
        let query = text(self.ctrl(CUE_QUERY));
        if query == self.cues.query {
            return;
        }
        self.cues.query = query;
        self.cue_apply_query();
        self.layout_tool();
    }

    fn cue_apply_query(&mut self) {
        self.cues.matches = subtitle_cues::search(&self.cues.lines, &self.cues.query);
        self.cue_refresh_list();
        let row = if self.cues.query.trim().is_empty() {
            self.cues
                .active
                .and_then(|i| self.cues.matches.binary_search(&i).ok())
        } else {
            None
        }
        .or_else(|| (!self.cues.matches.is_empty()).then_some(0));
        unsafe {
            SendMessageW(
                self.ctrl(CUE_ROWS),
                LB_SETCURSEL,
                row.unwrap_or(usize::MAX),
                0,
            );
        }
    }

    fn cue_refresh_list(&mut self) {
        let list = self.ctrl(CUE_ROWS);
        if list.is_null() {
            return;
        }
        self.cues.row_timing = Some(self.cue_timing());
        // Real row strings give each line an accessible name; rows are
        // still painted from the cue data.
        unsafe {
            let n = self.cues.matches.len();
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LB_RESETCONTENT, 0, 0);
            SendMessageW(list, LB_INITSTORAGE, n, (n * 128) as isize);
            for &i in &self.cues.matches {
                let cue = &self.cues.lines[i];
                let row = wide(&format!("{}  {}", self.cue_stamp(cue.start), cue.text));
                SendMessageW(list, LB_ADDSTRING, 0, row.as_ptr() as isize);
            }
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            InvalidateRect(list, null(), 0);
        }
    }

    pub(super) fn cue_row(&self, row: usize) -> Option<(&Cue, bool)> {
        let i = *self.cues.matches.get(row)?;
        Some((self.cues.lines.get(i)?, self.cues.active == Some(i)))
    }

    /// Track the line on screen. Costs one binary search per state update
    /// while this panel is open, and repaints only when the line changes.
    pub(super) fn cue_follow(&mut self) {
        if self.cues.lines.is_empty() {
            return;
        }
        let timing = self.cue_timing();
        if self.cues.row_timing != Some(timing) && !self.cues.matches.is_empty() {
            // Keep the native, accessible labels in sync with the painted
            // timestamps without losing the reader's selection or scroll.
            let list = self.ctrl(CUE_ROWS);
            let was_seekable = self.cues.row_timing.and_then(|old| old.span).is_some();
            unsafe {
                let row = SendMessageW(list, LB_GETCURSEL, 0, 0);
                let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0);
                self.cue_refresh_list();
                SendMessageW(list, LB_SETCURSEL, row as usize, 0);
                SendMessageW(list, LB_SETTOPINDEX, top.max(0) as usize, 0);
            }
            if was_seekable != timing.span.is_some() {
                self.layout_tool();
            }
        }
        let at = timing.source(self.state.position);
        let at = subtitle_cues::active(&self.cues.lines, at);
        if at == self.cues.active {
            return;
        }
        self.cues.active = at;
        let list = self.ctrl(CUE_ROWS);
        if list.is_null() {
            return;
        }
        unsafe {
            InvalidateRect(list, null(), 0);
            // Keep the current line in view unless the reader is browsing.
            if GetFocus() != list
                && let Some(row) = at.and_then(|i| self.cues.matches.binary_search(&i).ok())
            {
                let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
                let mut client = RECT::default();
                GetClientRect(list, &mut client);
                let item = SendMessageW(list, LB_GETITEMHEIGHT, 0, 0).max(1) as i32;
                let visible = (client.bottom / item).max(1) as usize;
                if row < top || row >= top + visible {
                    SendMessageW(list, LB_SETTOPINDEX, row.saturating_sub(2), 0);
                }
            }
        }
    }

    pub(super) fn cue_play_selected(&mut self) {
        if !self.loaded || self.drawer != Drawer::Transcript {
            return;
        }
        let list = self.ctrl(CUE_ROWS);
        let row = unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) };
        let row = if row < 0 && !self.cues.matches.is_empty() {
            unsafe { SendMessageW(list, LB_SETCURSEL, 0, 0) };
            0
        } else {
            row
        };
        let Some(start) = usize::try_from(row)
            .ok()
            .and_then(|r| self.cue_row(r))
            .map(|(cue, _)| cue.start)
        else {
            return;
        };
        self.seek(self.cue_timing().displayed(start));
    }

    pub(super) fn cue_copy_selected(&mut self) {
        if !self.loaded || self.drawer != Drawer::Transcript {
            return;
        }
        let Some((cue, _)) = self.cue_row(self.selected(CUE_ROWS) as usize) else {
            return;
        };
        self.notify(match unsafe { session::copy_text(self.hwnd, &cue.text) } {
            Ok(()) => "Subtitle line copied.".into(),
            Err(message) => message,
        });
    }

    pub(super) fn cue_query_down(&mut self) {
        let list = self.ctrl(CUE_ROWS);
        if self.cues.matches.is_empty() || list.is_null() {
            return;
        }
        unsafe {
            if SendMessageW(list, LB_GETCURSEL, 0, 0) < 0 {
                SendMessageW(list, LB_SETCURSEL, 0, 0);
            }
            SetFocus(list);
        }
        self.layout_tool();
    }

    pub(super) fn cue_status(&self) -> String {
        let total = self.cues.lines.len();
        if total == 0 {
            String::new()
        } else if self.cues.query.trim().is_empty() {
            format!("{total} lines")
        } else {
            format!("{} of {total}", self.cues.matches.len())
        }
    }

    pub(super) fn layout_cue_tool(&self, put: &mut impl FnMut(usize, i32, i32, i32, i32, bool)) {
        let (w, h): (i32, i32) = (self.tool.width, self.tool.height);
        let x = 18;
        let a = w - 36;
        let ready = self.loaded && self.info.motion_video();
        // Keep the field enabled while lines load or the file changes, so
        // focus and typing are never dropped; an empty filter is harmless.
        put(CUE_QUERY, x, 104, a, 32, true);
        if !self.cues.matches.is_empty() {
            put(CUE_ROWS, x + 1, 175, a - 2, (h - 61 - 187).max(70), true);
        } else if unsafe { GetFocus() } == self.ctrl(CUE_ROWS) {
            // The list is about to hide; don't leave focus on it.
            unsafe { SetFocus(self.ctrl(CUE_QUERY)) };
        }
        let selected = unsafe { SendMessageW(self.ctrl(CUE_ROWS), LB_GETCURSEL, 0, 0) } >= 0;
        let can_use = ready && !self.cues.matches.is_empty() && selected;
        let w = (a - 16 - 24) / 3;
        put(CUE_LOAD, x, h - 61, a - 2 * w - 16, 34, self.loaded);
        put(CUE_COPY, x + a - 2 * w - 8, h - 61, w, 34, can_use);
        put(
            CUE_GO,
            x + a - w,
            h - 61,
            w,
            34,
            can_use && self.seek_span().is_some(),
        );
    }

    pub(super) fn paint_cue_tool(&self, p: &Canvas, x: i32, a: i32) {
        let h = self.tool.height;
        p.label([x, 82, a - 140, 20], "Find a line", 13, 550, MUTED, LEFT);
        p.mono(
            [x + a - 140, 82, 140, 20],
            &self.cue_status(),
            11,
            ACCENT,
            RIGHT,
        );
        let source = if self.cues.label.is_empty() {
            "No searchable subtitle track".into()
        } else {
            format!("From  {}", self.cues.label)
        };
        p.label([x, 144, a, 22], &source, 12, 450, MUTED, LEFT);
        let list_h = (h - 61 - 187).max(70);
        p.fill(x, 174, a, list_h + 2, LINE);
        p.fill(x + 1, 175, a - 2, list_h, 0x161d28);
        if self.cues.matches.is_empty() {
            let (headline, detail, problem) = match self.cues.note {
                Some((note, problem)) => {
                    let split = note.split_once(". ").filter(|_| note.chars().count() > 58);
                    match split {
                        Some((first, rest)) => (format!("{first}."), rest.to_owned(), problem),
                        None => (note.to_owned(), String::new(), problem),
                    }
                }
                None if !self.cues.lines.is_empty() => (
                    "No matching lines".into(),
                    "Try fewer or different words.".into(),
                    false,
                ),
                None => (
                    "Nothing to search yet".into(),
                    "Load an SRT, WebVTT, ASS or SSA file.".into(),
                    false,
                ),
            };
            p.label(
                [x + 14, 190, a - 28, 26],
                &headline,
                14,
                600,
                if problem { CORAL } else { TEXT },
                LEFT,
            );
            p.label([x + 14, 216, a - 28, 22], &detail, 13, 400, MUTED, LEFT);
        }
    }
}

//! Search the lines of a local SRT or WebVTT subtitle file and jump to one.
//! Embedded, styled (ASS/SSA) and image subtitles are explained, not guessed.
//! Nothing is uploaded, stored or looked up online.
use super::*;
use crate::subtitle_cues::{self, Cue, Format};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const READY: u32 = WM_APP + 50;

struct Loader {
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    done: mpsc::Receiver<Result<Vec<Cue>, &'static str>>,
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Cues {
    path: Option<PathBuf>,
    label: String,
    lines: Vec<Cue>,
    matches: Vec<usize>,
    query: String,
    active: Option<usize>,
    loader: Option<Loader>,
    note: Option<(&'static str, bool)>,
}

/// Which local file to read for the current tracks, or why there is none.
fn pick_source(subs: &[engine::Track]) -> Result<(PathBuf, String), &'static str> {
    let readable = |t: &engine::Track| {
        t.external
            .as_ref()
            .filter(|p| p.is_absolute() && Format::of(p).is_some())
            .cloned()
    };
    // mpv titles a sidecar from its file name and codec; the name says it all.
    let named = |_: &engine::Track, path: &Path| {
        path.file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let fallback = || {
        subs.iter()
            .find_map(|t| readable(t).map(|p| (named(t, &p), p)))
            .map(|(label, p)| (p, label))
    };
    if let Some(t) = subs.iter().find(|t| t.selected) {
        if let Some(path) = readable(t) {
            return Ok((path.clone(), named(t, &path)));
        }
        // Offer a loaded readable file, but never pass it off as the
        // subtitles currently shown.
        if let Some((path, label)) = fallback() {
            return Ok((path, format!("{label}  (not the subtitles on screen)")));
        }
        return Err(if t.external.is_some() {
            "This subtitle file is styled (ASS/SSA) or another format. Search reads SRT and WebVTT."
        } else if !t.text_subtitle {
            "These subtitles are images (PGS, VobSub or DVB), so they have no text. Load an SRT or WebVTT file."
        } else {
            "Embedded subtitle tracks can't be searched. Load the same subtitles as SRT or WebVTT."
        });
    }
    fallback().ok_or(if subs.is_empty() {
        "This video has no subtitles. Load an SRT or WebVTT file to search its lines."
    } else {
        "Choose or load an SRT or WebVTT subtitle file to search its lines."
    })
}

impl App {
    fn cue_delay(&self) -> f64 {
        if self.state.delay.is_finite() {
            self.state.delay
        } else {
            0.
        }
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
        self.cues.path = None;
    }

    /// Follow the selected subtitle track. Reads a file only when it changed.
    pub(super) fn cue_sync_source(&mut self) {
        if self.drawer != Drawer::Transcript {
            return;
        }
        match pick_source(&self.info.subs) {
            Ok((path, label)) => {
                self.cues.label = label;
                if self.cues.path.as_ref() != Some(&path) {
                    self.cue_load(path);
                }
            }
            Err(why) => {
                self.cues.loader = None;
                self.cues.path = None;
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

    fn cue_load(&mut self, path: PathBuf) {
        let (send, done) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let file = path.clone();
        let owner = self.hwnd as usize;
        let started = std::thread::Builder::new()
            .name("fio-subtitle-text".into())
            .spawn(move || {
                let result = subtitle_cues::read(&file, &stop);
                if send.try_send(result).is_ok() {
                    unsafe {
                        PostMessageW(owner as HWND, READY, 0, 0);
                    }
                }
            });
        self.cues.path = Some(path.clone());
        self.cues.lines.clear();
        self.cues.matches.clear();
        self.cues.active = None;
        if started.is_ok() {
            self.cues.loader = Some(Loader { path, cancel, done });
            self.cues.note = Some(("Reading subtitle lines…", false));
        } else {
            self.cues.loader = None;
            self.cues.note = Some(("Couldn't read this subtitle file.", true));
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
        if self.cues.path.as_ref() != Some(&loader.path) {
            self.cues.loader = None;
            return;
        }
        self.cues.loader = None;
        match result {
            Ok(lines) => {
                self.cues.lines = lines;
                self.cues.note = None;
            }
            Err(why) => {
                self.cues.lines.clear();
                self.cues.note = Some((why, true));
            }
        }
        self.cue_apply_query();
        self.cue_follow();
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
            (!self.cues.matches.is_empty()).then_some(0)
        };
        unsafe {
            SendMessageW(
                self.ctrl(CUE_ROWS),
                LB_SETCURSEL,
                row.unwrap_or(usize::MAX),
                0,
            );
        }
    }

    fn cue_refresh_list(&self) {
        let list = self.ctrl(CUE_ROWS);
        if list.is_null() {
            return;
        }
        // Real row strings give each line an accessible name; rows are
        // still painted from the cue data.
        unsafe {
            let n = self.cues.matches.len();
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LB_RESETCONTENT, 0, 0);
            SendMessageW(list, LB_INITSTORAGE, n, (n * 128) as isize);
            for &i in &self.cues.matches {
                let cue = &self.cues.lines[i];
                let row = wide(&format!("{}  {}", stamp(cue.start, false), cue.text));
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
        let at = subtitle_cues::active(&self.cues.lines, self.state.position - self.cue_delay());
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
        // A subtitle delay shifts when each line appears on screen.
        self.seek(start + self.cue_delay());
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
            format!("{total} LINES")
        } else {
            format!("{} OF {total}", self.cues.matches.len())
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
        put(CUE_LOAD, x, h - 61, 176, 34, self.loaded);
        put(
            CUE_GO,
            x + a - 176,
            h - 61,
            176,
            34,
            ready && !self.cues.matches.is_empty() && selected,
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
            "No searchable subtitle file".into()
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
                    "Load an SRT or WebVTT subtitle file.".into(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn track(label: &str, selected: bool, text: bool, external: Option<&str>) -> engine::Track {
        engine::Track {
            id: 1,
            label: label.into(),
            selected,
            secondary: false,
            text_subtitle: text,
            external: external.map(PathBuf::from),
        }
    }

    #[test]
    fn picks_selected_sidecar_or_explains_why_not() {
        let srt = track("English", true, true, Some(r"C:\Films\a.en.srt"));
        assert_eq!(
            pick_source(&[srt]).unwrap().0,
            PathBuf::from(r"C:\Films\a.en.srt")
        );
        let ass = track("Styled", true, true, Some(r"C:\Films\a.ass"));
        assert!(pick_source(&[ass]).unwrap_err().contains("ASS"));
        let pgs = track("PGS", true, false, None);
        assert!(
            pick_source(std::slice::from_ref(&pgs))
                .unwrap_err()
                .contains("images")
        );
        let embedded = track("Embedded", true, true, None);
        assert!(
            pick_source(std::slice::from_ref(&embedded))
                .unwrap_err()
                .contains("Embedded")
        );
        // An unselected readable sidecar is still useful when the selected
        // track can't be read.
        let vtt = track("Spare", false, true, Some(r"C:\Films\a.vtt"));
        let (path, label) = pick_source(&[pgs, vtt.clone()]).unwrap();
        assert_eq!(path, PathBuf::from(r"C:\Films\a.vtt"));
        assert!(label.ends_with("(not the subtitles on screen)"), "{label}");
        // With nothing selected the loaded file is simply the source.
        assert_eq!(pick_source(&[vtt]).unwrap().1, "a.vtt");
        assert!(pick_source(&[]).unwrap_err().contains("no subtitles"));
        let relative = track("Odd", true, true, Some("a.srt"));
        assert!(pick_source(&[relative]).is_err());
    }
}

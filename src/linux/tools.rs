//! Subtitle search, the sleep timer, black-bar crop, timing offsets and
//! Keep on top for the GTK shell. Parsing, measurement and countdown rules
//! are shared with the Windows player; only the presentation differs.
use super::Desktop;
use crate::{
    letterbox::{self, Crop, Geometry},
    sleep_clock,
    subtitle_cues::{self, Cue, Source, TrackRef},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// GTK combo menus stay responsive with a bounded number of rows.
const SHOWN_RESULTS: usize = 300;

/// Use the same playback clock for search labels and the actual seek.
fn cue_position(start: f64, (delay, speed): (f64, f64), duration: f64) -> f64 {
    let at = (start * speed + delay).max(0.);
    if duration > 0. { at.min(duration) } else { at }
}

#[test]
fn search_times_include_speed_delay_and_media_bounds() {
    assert_eq!(cue_position(4., (0.3, 1.25), 9.), 5.3);
    assert_eq!(cue_position(0.2, (-0.5, 1.), 9.), 0.);
    assert_eq!(cue_position(8., (2., 1.), 9.), 9.);
    assert_eq!(cue_position(8., (2., 1.), 0.), 10.);
}

type Loaded = Result<(Vec<Cue>, String), &'static str>;

#[derive(Default)]
pub(super) struct Tools {
    sleep_until: Option<Instant>,
    pub(super) sleep_at_end: bool,
    sleep_warned: bool,
    crop: Option<(Crop, Geometry)>,
    crop_applied: bool,
    cue_source: Option<Source>,
    cues: Vec<Cue>,
    matches: Vec<usize>,
    cue_active: Option<usize>,
    cue_loading: Option<(mpsc::Receiver<Loaded>, Arc<AtomicBool>)>,
    cue_note: String,
    pinned: bool,
}

impl Drop for Tools {
    fn drop(&mut self) {
        if let Some((_, cancel)) = &self.cue_loading {
            cancel.store(true, Ordering::Release);
        }
    }
}

impl Desktop {
    // ----- Sleep timer -------------------------------------------------

    pub(super) fn sleep_choices(&self) {
        let mut rows = vec!["Off".to_owned()];
        rows.extend(
            sleep_clock::PRESETS
                .iter()
                .map(|m| sleep_clock::preset_label(*m)),
        );
        rows.push("When this file ends".into());
        self.ui.choices("sleep", &rows, Some(0));
    }

    pub(super) fn sleep_select(&mut self, row: usize) {
        self.sleep_cancel(false);
        if row == 0 {
            self.toast("Sleep timer off.");
        } else if let Some(minutes) = sleep_clock::PRESETS.get(row - 1) {
            self.tools.sleep_until = Some(Instant::now() + Duration::from_secs(minutes * 60));
            self.toast("Sleep timer on. Click the Sleep badge to cancel it.");
        } else if self.repeat {
            self.toast("Turn off Repeat first: a repeating file never ends.");
        } else if self.loaded && !self.live && self.duration > 0. {
            self.tools.sleep_at_end = true;
            self.toast("Playback will pause when this file ends.");
        } else {
            self.toast("Open a file with a known length first.");
        }
        let armed = self.tools.sleep_until.is_some() || self.tools.sleep_at_end;
        self.ui.choose("sleep", if armed { row } else { 0 });
        self.sleep_badge();
    }

    pub(super) fn sleep_cancel(&mut self, announce: bool) {
        let armed = self.tools.sleep_until.is_some() || self.tools.sleep_at_end;
        self.tools.sleep_until = None;
        self.tools.sleep_at_end = false;
        self.tools.sleep_warned = false;
        self.ui.choose("sleep", 0);
        self.sleep_badge();
        if armed && announce {
            self.toast("Sleep timer cancelled.");
        }
    }

    fn sleep_badge(&self) {
        let text = match self.tools.sleep_until {
            Some(at) => Some(
                sleep_clock::countdown(at.saturating_duration_since(Instant::now()))
                    .trim_start_matches("pauses in ")
                    .to_owned(),
            ),
            None if self.tools.sleep_at_end => Some("at file end".into()),
            None => None,
        };
        self.ui.show("sleep_badge", text.is_some());
        if let Some(text) = text {
            self.ui.label("sleep_text", &format!("Sleep · {text}  ✕"));
        }
    }

    /// Runs with the regular clock tick; nothing extra while off.
    pub(super) fn sleep_tick(&mut self) {
        let Some(at) = self.tools.sleep_until else {
            return;
        };
        let left = at.saturating_duration_since(Instant::now());
        if left.is_zero() {
            // A file still opening (slow share, stream) would start playing
            // after this: wait and pause it once it is up.
            if self.source.is_some() && !self.loaded {
                return;
            }
            self.sleep_cancel(false);
            self.sleep_pause("Sleep timer paused playback.");
            return;
        }
        if left <= sleep_clock::WARN && !self.tools.sleep_warned {
            self.tools.sleep_warned = true;
            self.motion();
            self.toast("Pausing in 1 minute. Click the Sleep badge to keep watching.");
        }
        self.sleep_badge();
    }

    fn sleep_pause(&mut self, message: &str) {
        // `self.paused` can still be the last file's here.
        if self.loaded {
            let _ = self.player.set("pause", "yes");
        }
        self.toast(message);
    }

    /// The playing file just ended. True when the timer consumed the end.
    pub(super) fn sleep_at_end_reached(&mut self) -> bool {
        if !self.tools.sleep_at_end {
            return false;
        }
        self.sleep_cancel(false);
        self.sleep_pause("Sleep timer: stopped at the end of this file.");
        true
    }

    pub(super) fn sleep_file_changed(&mut self) {
        if self.tools.sleep_at_end {
            self.sleep_cancel(false);
            self.toast("Sleep timer cancelled: a different file opened.");
        }
    }

    pub(super) fn sleep_repeat_changed(&mut self) {
        if self.repeat && self.tools.sleep_at_end {
            self.sleep_cancel(false);
            self.toast("Repeat is on, so the end-of-file sleep timer was cancelled.");
        }
    }

    // ----- Black-bar crop ----------------------------------------------

    fn rotated(&self) -> bool {
        // A software surface turns the picture in a filter, so mpv's own
        // rotation reads 0 there; ask the file and the Rotate button too.
        (super::turn::tagged(&self.player) + self.turn).rem_euclid(360) != 0
            || self
                .player
                .number("video-params/rotate")
                .is_some_and(|r| (r as i64).rem_euclid(360) != 0)
    }

    pub(super) fn crop_ui(&self) {
        let usable = self.loaded && self.tracks.video && !self.tracks.still;
        self.ui
            .enable("crop_detect", usable && !self.tools.crop_applied);
        self.ui.enable(
            "crop_apply",
            usable && self.tools.crop.is_some() && !self.tools.crop_applied,
        );
        self.ui.enable("crop_reset", self.tools.crop_applied);
    }

    fn crop_state(&self, note: &str) {
        let text = match self.tools.crop {
            Some((crop, geometry)) => {
                let ratio = letterbox::displayed_ratio(crop, geometry)
                    .map(|r| format!(" · {r:.2}:1"))
                    .unwrap_or_default();
                let state = if self.tools.crop_applied {
                    "Applied to this file."
                } else {
                    "Not applied yet."
                };
                format!("{} × {}{ratio}. {state} {note}", crop.w, crop.h)
            }
            None => note.to_owned(),
        };
        self.ui.label("crop_state", text.trim());
        self.crop_ui();
    }

    pub(super) fn crop_detect(&mut self) {
        if !self.loaded || !self.tracks.video {
            return self.crop_state("Open a video to crop black bars.");
        }
        if self.rotated() {
            return self.crop_state("Crop is available only for unrotated video.");
        }
        let found = self
            .player
            .letterbox_frame()
            .and_then(|m| m.crop().map(|c| (c, m.geometry)));
        match found {
            Ok((Some(crop), geometry)) => {
                // Repeated measurements only ever keep more picture.
                let crop = match self.tools.crop {
                    Some((old, g))
                        if (g.source_w, g.source_h) == (geometry.source_w, geometry.source_h) =>
                    {
                        old.union(crop)
                    }
                    _ => crop,
                };
                self.tools.crop = Some((crop, geometry));
                self.crop_state("Review, then Apply.");
            }
            Ok((None, _)) => self.crop_state("No black bars found in this frame."),
            Err(why) => self.crop_state(why),
        }
    }

    pub(super) fn crop_apply(&mut self) -> Result<(), String> {
        let Some((crop, _)) = self.tools.crop else {
            return Ok(());
        };
        if self.rotated() {
            self.crop_state("Crop is available only for unrotated video.");
            return Ok(());
        }
        self.player.set("video-crop", &crop.mpv())?;
        self.tools.crop_applied = true;
        self.crop_state("Reset restores the full frame.");
        Ok(())
    }

    pub(super) fn crop_reset(&mut self) -> Result<(), String> {
        if self.tools.crop_applied {
            self.player.set("video-crop", "")?;
            self.tools.crop_applied = false;
        }
        self.crop_state("Full frame restored.");
        Ok(())
    }

    /// A new file, or a turned picture, never keeps a crop.
    pub(super) fn crop_forget(&mut self) {
        let _ = self.player.set("video-crop", "");
        self.tools.crop = None;
        self.tools.crop_applied = false;
        self.crop_state("Pause on a bright scene, then detect.");
    }

    // ----- Timing offsets ----------------------------------------------

    pub(super) fn offsets_ui(&self) {
        let sub = self.player.number("sub-delay").unwrap_or_default();
        let audio = self.player.number("audio-delay").unwrap_or_default();
        let speed = self.player.number("sub-speed").unwrap_or(1.);
        self.ui
            .choose("sub_speed", crate::media::subtitle_speed(speed));
        self.ui.label("sub_delay_text", &format!("{sub:+.2} s"));
        self.ui
            .label("audio_delay_text", &format!("{:+.0} ms", audio * 1000.));
        if self.ui.searching() && !self.tools.matches.is_empty() {
            self.refresh_cue_rows(&self.ui.entry("cue_query"));
        }
    }

    pub(super) fn nudge(&mut self, property: &str, step: f64) -> Result<(), String> {
        let value = (self.player.number(property).unwrap_or_default() + step).clamp(-10., 10.);
        // Round away float drift so 0.1 steps return exactly to zero.
        self.player
            .set(property, &format!("{:.3}", (value * 1000.).round() / 1000.))?;
        self.offsets_ui();
        Ok(())
    }

    /// Shifts the timing so the next or previous line shows right now.
    pub(super) fn sub_step(&mut self, next: bool) -> Result<(), String> {
        if self.player.number("sid").is_none_or(|v| v <= 0.) {
            self.toast("Turn on subtitles to change their timing.");
            return Ok(());
        }
        let step = if next { "1" } else { "-1" };
        self.player.command(&["sub-step", step])?;
        self.offsets_ui();
        let now = self.player.number("sub-delay").unwrap_or_default();
        self.toast(&format!("Subtitle delay {now:+.2} s"));
        Ok(())
    }

    pub(super) fn sub_copy(&mut self) {
        let line = self.player.get("sub-text");
        let line = line.trim();
        if line.is_empty() {
            self.toast("No subtitle text on screen to copy.");
        } else {
            super::clip::copy_text(line);
            self.toast("Subtitle line copied.");
        }
    }

    pub(super) fn offsets_reset(&mut self) {
        let _ = self.player.set("sub-delay", "0");
        let _ = self.player.set("audio-delay", "0");
        let _ = self.player.set("sub-speed", "1");
        self.offsets_ui();
    }

    // ----- Keep on top -------------------------------------------------

    pub(super) fn pin(&mut self) {
        let on = self.ui.toggled("pin");
        if on && self.ui.wayland() {
            // GTK's request does nothing there; don't show it as working.
            self.ui.untoggle("pin");
            self.ui.button_label("pin", "Keep on top: off");
            self.toast(
                "Wayland doesn't let apps keep themselves on top. Use Always on Top in the window's own menu (Alt+Space).",
            );
            return;
        }
        self.tools.pinned = on;
        self.ui.button_label(
            "pin",
            if on {
                "Keep on top: on"
            } else {
                "Keep on top: off"
            },
        );
        self.ui.keep_above(on);
    }

    // ----- Subtitle search ---------------------------------------------

    pub(super) fn cue_open(&mut self) {
        if !self.loaded || !self.tracks.video {
            self.toast("Open a video to search its subtitle lines.");
            return;
        }
        self.ui.pop("search");
        self.cue_sync();
    }

    /// Follow the selected subtitle track; read a file only when it changed.
    pub(super) fn cue_sync(&mut self) {
        // Metadata also refreshes during ordinary playback. Never scan a
        // container just because a file opened or a language changed.
        if !self.ui.searching() {
            return;
        }
        let tracks: Vec<_> = self
            .tracks
            .subs
            .iter()
            .map(|t| TrackRef {
                selected: t.selected,
                text: t.text,
                external: t.external.as_deref(),
                embedded: t.embedded,
            })
            .collect();
        match subtitle_cues::pick_source(&tracks, self.file_path()) {
            Ok(source) => {
                if self.tools.cue_source.as_ref() == Some(&source) {
                    // Metadata changes must not move the user's selection.
                    self.refresh_cue_rows(&self.ui.entry("cue_query"));
                    return;
                }
                self.cue_load(source);
            }
            Err(why) => {
                self.cues_clear();
                self.tools.cue_note = why.to_owned();
            }
        }
        self.cue_results();
    }

    fn cues_clear(&mut self) {
        if let Some((_, cancel)) = self.tools.cue_loading.take() {
            cancel.store(true, Ordering::Release);
        }
        self.tools.cue_source = None;
        self.tools.cues.clear();
        self.tools.matches.clear();
        self.tools.cue_active = None;
    }

    /// Forget lines from the previous file; keep the typed words.
    pub(super) fn cues_forget(&mut self) {
        self.cues_clear();
        self.tools.cue_note.clear();
        self.cue_results();
    }

    /// Re-read on the next sync, for an edited file at the same path.
    pub(super) fn cue_expect_reload(&mut self) {
        self.cues_clear();
    }

    fn cue_load(&mut self, source: Source) {
        self.cues_clear();
        let (send, done) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let file = source.clone();
        let lang = self.languages.subtitles;
        let started = std::thread::Builder::new()
            .name("fio-subtitle-text".into())
            .spawn(move || {
                let result = file.load(lang, &stop);
                if send.send(result).is_ok() {
                    unsafe { super::ffi::g_main_context_wakeup(std::ptr::null_mut()) }
                }
            });
        if started.is_err() {
            self.tools.cue_note = "Couldn't start subtitle search. Try again.".into();
            return;
        }
        self.tools.cue_source = Some(source);
        self.tools.cue_loading = Some((done, cancel));
        self.tools.cue_note = "Reading subtitle lines…".into();
    }

    /// Polled by the main loop; the reader thread wakes GLib when done.
    pub(super) fn cue_poll(&mut self) {
        let Some((done, _)) = &self.tools.cue_loading else {
            return;
        };
        if !self.ui.searching() {
            self.cues_clear();
            return;
        }
        let result = match done.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Couldn't read this subtitle file."),
        };
        self.tools.cue_loading = None;
        match result {
            Ok((lines, label)) => {
                self.tools.cues = lines;
                self.tools.cue_note = label;
            }
            Err(why) => self.tools.cue_note = why.to_owned(),
        }
        self.cue_results();
    }

    pub(super) fn cue_results(&mut self) {
        let query = self.ui.entry("cue_query");
        self.tools.cue_active = None;
        self.tools.matches = subtitle_cues::search(&self.tools.cues, &query);
        self.cue_rows(&query, 0);
    }

    fn refresh_cue_rows(&self, query: &str) {
        self.cue_rows(query, self.ui.selection("cue_results").unwrap_or(0));
    }

    fn cue_rows(&self, query: &str, selected: usize) {
        // Leave the player alone on file changes when no search is active.
        let shift = if self.tools.matches.is_empty() {
            (0., 1.)
        } else {
            self.cue_shift()
        };
        let rows: Vec<String> = self
            .tools
            .matches
            .iter()
            .take(SHOWN_RESULTS)
            .map(|&i| {
                let cue = &self.tools.cues[i];
                let position = cue_position(cue.start, shift, self.duration);
                format!(
                    "{}   {}",
                    crate::review_notes::stamp(position, true),
                    cue.text
                )
            })
            .collect();
        let total = self.tools.cues.len();
        let count = if total == 0 {
            String::new()
        } else if self.tools.matches.len() > SHOWN_RESULTS {
            format!(
                "{} of {total} lines · Showing the first {SHOWN_RESULTS} · ",
                self.tools.matches.len()
            )
        } else if query.trim().is_empty() {
            if total == 1 {
                "1 line · ".to_owned()
            } else {
                format!("{total} lines · ")
            }
        } else {
            format!("{} of {total} lines · ", self.tools.matches.len())
        };
        self.ui
            .label("cue_status", &format!("{count}{}", self.tools.cue_note));
        if rows.is_empty() {
            self.ui.choices(
                "cue_results",
                &[if total == 0 {
                    "No lines to show"
                } else {
                    "No matching lines"
                }],
                Some(0),
            );
        } else {
            self.ui
                .choices("cue_results", &rows, Some(selected.min(rows.len() - 1)));
        }
        self.ui.enable("cue_results", !rows.is_empty());
        self.ui.enable("cue_copy", !rows.is_empty());
        self.ui
            .enable("cue_play", !rows.is_empty() && self.can_seek());
    }

    /// The subtitle delay and speed: a line written for `t` shows at
    /// `t * speed + delay`.
    fn cue_shift(&self) -> (f64, f64) {
        (
            self.player.number("sub-delay").unwrap_or_default(),
            self.player.number("sub-speed").unwrap_or(1.).max(0.1),
        )
    }

    fn selected_cue(&self, row: Option<usize>) -> Option<&Cue> {
        let row = row
            .or_else(|| self.ui.selection("cue_results"))
            .unwrap_or(0);
        self.tools
            .matches
            .get(row)
            .filter(|_| row < SHOWN_RESULTS)
            .and_then(|&i| self.tools.cues.get(i))
    }

    pub(super) fn cue_copy(&mut self) {
        if let Some(cue) = self.selected_cue(None) {
            super::clip::copy_text(&cue.text);
            self.toast("Subtitle line copied.");
        }
    }

    /// Play from the chosen row (or the first match).
    pub(super) fn cue_play(&mut self, row: Option<usize>) -> Result<(), String> {
        if let Some(cue) = self.selected_cue(row) {
            self.seek(cue_position(cue.start, self.cue_shift(), self.duration))?;
        }
        Ok(())
    }

    /// Keep the current line selected while the list shows every line.
    pub(super) fn cue_follow(&mut self) {
        if self.tools.cues.is_empty()
            || !self.ui.searching()
            || !self.ui.entry("cue_query").trim().is_empty()
        {
            return;
        }
        let (delay, speed) = self.cue_shift();
        let at = subtitle_cues::active(&self.tools.cues, (self.position - delay) / speed);
        if at != self.tools.cue_active {
            self.tools.cue_active = at;
            if let Some(i) = at.filter(|&i| i < SHOWN_RESULTS) {
                self.ui.choose("cue_results", i);
            }
        }
    }
}

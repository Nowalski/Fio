//! Clip-scoped annotations and in-picture navigation. No video inference,
//! media uploads, background scanning or blanket content promises.
use super::*;
use crate::viewing::{self, Bookmark, Kind, MarkerAction, Range, SceneFile, Warnings};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
struct Cue {
    range: Range,
    from_chapter: bool,
    /// An end-credits chapter: skip goes past it, or to the next file.
    credits: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SceneDraft {
    label: String,
    start: String,
    end: String,
    target: String,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SceneNotice {
    Error(&'static str),
    Info(&'static str),
    Remove,
    Discard,
}

fn scene_candidate(draft: &SceneDraft, duration: f64) -> Result<Range, (usize, &'static str)> {
    let label = viewing::scrub_text(&draft.label);
    if label.is_empty() {
        return Err((SCENE_LABEL, "Give the marker a name."));
    }
    let start = core::parse_time(&draft.start)
        .filter(|&at| at < duration - 0.1)
        .ok_or((
            SCENE_FROM,
            "Enter a start inside the video, e.g. 01:24.000.",
        ))?;
    let end = core::parse_time(&draft.end)
        .filter(|&at| at <= duration - 0.1)
        .ok_or((
            SCENE_UNTIL,
            "Enter an end inside the video, e.g. 01:28.000.",
        ))?;
    if end - start < 0.25 {
        return Err((
            SCENE_UNTIL,
            "End must be at least 0.25 seconds after start.",
        ));
    }
    let action = if draft.kind == Kind::Action {
        let to = core::parse_time(&draft.target)
            .filter(|&at| at < duration - 0.1 && (at < start || at >= end))
            .ok_or((
                SCENE_TARGET,
                "Choose a jump target inside the video, outside this range.",
            ))?;
        Some(MarkerAction::Jump { to })
    } else {
        None
    };
    Ok(Range {
        kind: draft.kind,
        start,
        end,
        label,
        action,
    })
}

#[derive(Default)]
pub(super) struct Viewing {
    ranges: Vec<Range>,
    tried_scenes: bool,
    saved_scenes: Option<(SceneFile, Vec<Range>)>,
    editing: Option<usize>,
    editing_kind: Kind,
    draft_base: Option<SceneDraft>,
    scene_notice: Option<SceneNotice>,
    reading: Option<(viewing::BookFile, Vec<Bookmark>)>,
    level: Warnings,
    cue: Option<Cue>,
    dismissal: Option<Range>,
    skipping: Option<(Range, Instant)>,
    /// An intro was already skipped automatically in this file.
    auto_skipped: bool,
    credits_skipped: bool,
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
        if self.drawer == Drawer::Scenes {
            self.close_tool(false);
        }
    }

    /// Bind annotations to the file admitted by the playback engine. A
    /// replacement observed at the path must not acquire the old clip’s marks.
    pub(super) fn viewing_media(&self) -> Option<(&Path, core::Identity)> {
        let path = self.queue.playing()?;
        let identity = self.source_identity?;
        (core::Identity::of(path) == Some(identity)).then_some((path, identity))
    }

    fn playing_bookfile(&self) -> Option<viewing::BookFile> {
        let (path, identity) = self.viewing_media()?;
        viewing::BookFile::for_identity(path, identity)
    }

    fn playing_scenefile(&self) -> Option<SceneFile> {
        let (path, identity) = self.viewing_media()?;
        SceneFile::for_identity(path, identity)
    }

    pub(super) fn refresh_bookmarks(&mut self) {
        if self.private || !self.local_viewing() {
            self.viewing.reading = None;
            return;
        }
        let current = self
            .queue
            .playing()
            .map(Path::to_path_buf)
            .zip(self.source_identity);
        if current.is_some() && self.viewing.reading.is_some() && self.bookmarks_for == current {
            return;
        }
        self.viewing.reading = self.playing_bookfile().map(|key| {
            let items = key.read().unwrap_or_default();
            (key, items)
        });
        self.bookmarks_for = self.viewing.reading.is_some().then_some(current).flatten();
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
        let Some(key) = self.playing_bookfile() else {
            self.notify(
                "This file changed or cannot be identified. Reopen it before saving bookmarks.",
            );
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
                // Show the new timeline mark now, even while paused.
                self.footer();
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
        if !remove {
            // These were read for the file that is playing. Asking a sleeping
            // drive about it again could freeze the window.
            let at = b.at();
            self.seek(at);
            return;
        }
        if self.playing_bookfile().as_ref() != Some(key) {
            self.viewing.reading = None;
            self.notify("This file changed. Reopen it before using bookmarks.");
            return;
        }
        let millis = b.millis;
        match key.change(|items| items.retain(|x| x.millis != millis)) {
            Ok(next) => {
                self.viewing.reading = Some((key.clone(), next));
                self.footer();
                self.notify("Bookmark removed.");
            }
            Err(_) => self.notify("Couldn't remove this bookmark. Try again."),
        }
    }

    pub(super) fn load_scene_ranges(&mut self, file: &Path) {
        if !self.local_viewing() {
            return;
        }
        if !self.scene_can_replace_draft() {
            return;
        }
        if !preview::local_file(file) {
            self.notify("Choose a local Fio scene marker file.");
            return;
        }
        match viewing::read_ranges(file, self.state.duration) {
            Ok(ranges) => {
                let n = ranges.len();
                self.viewing.ranges = ranges;
                // A new import cannot inherit automatic behavior from a
                // previously reviewed set. Until the user edits or exports,
                // imported rows are a session overlay over their saved rows.
                self.viewing.level = Warnings::Off;
                self.scene_invalidate();
                self.scene_draft(None);
                self.notify(format!(
                    "Loaded {n} scene markers for this session. Warnings are off."
                ));
                self.update_scene_cue();
            }
            Err(why) => self.notify(why),
        }
    }

    fn scene_invalidate(&mut self) {
        self.viewing.skipping = None;
        self.viewing.dismissal = None;
        self.viewing.cue = None;
        self.preview_cancel(false);
        self.layout_scene_cue();
    }

    pub(super) fn scene_initialize(&mut self) {
        if self.viewing.tried_scenes || !self.local_viewing() {
            return;
        }
        self.viewing.tried_scenes = true;
        if self.private {
            return;
        }
        // Saved bookmarks belong on the timeline from the start, not only
        // once a menu has read them.
        self.refresh_bookmarks();
        if !self.bookmarks().is_empty() {
            self.footer();
        }
        if let Some(key) = self.playing_scenefile() {
            match key.read(self.state.duration) {
                Ok(saved) => {
                    self.viewing.saved_scenes = Some((key, saved.clone()));
                    if self.viewing.ranges.is_empty() {
                        self.viewing.ranges = saved;
                    }
                }
                Err(_) => self.notify(
                    "Couldn't read saved scene markers. The original file was not changed.",
                ),
            }
        }
    }

    pub(super) fn scene_rows(&self) -> &[Range] {
        &self.viewing.ranges
    }

    pub(super) fn scene_kind(&self) -> Kind {
        self.viewing.editing_kind
    }

    pub(super) fn scene_editing(&self) -> bool {
        self.viewing.editing.is_some()
    }

    fn scene_fields(&self) -> SceneDraft {
        SceneDraft {
            label: text(self.ctrl(SCENE_LABEL)),
            start: text(self.ctrl(SCENE_FROM)),
            end: text(self.ctrl(SCENE_UNTIL)),
            target: text(self.ctrl(SCENE_TARGET)),
            kind: self.scene_kind(),
        }
    }

    pub(super) fn scene_dirty(&self) -> bool {
        self.drawer == Drawer::Scenes
            && self
                .viewing
                .draft_base
                .as_ref()
                .is_some_and(|base| *base != self.scene_fields())
    }

    pub(super) fn scene_removing(&self) -> bool {
        self.viewing.scene_notice == Some(SceneNotice::Remove)
    }

    fn scene_note(&mut self, notice: SceneNotice) {
        self.viewing.scene_notice = Some(notice);
        self.layout_tool();
    }

    pub(super) fn scene_status(&self) -> (&'static str, bool) {
        match self.viewing.scene_notice {
            Some(SceneNotice::Error(message)) => (message, true),
            Some(SceneNotice::Info(message)) => (message, false),
            Some(SceneNotice::Remove) => (
                "Remove this saved marker? Press Remove marker to confirm.",
                true,
            ),
            Some(SceneNotice::Discard) => {
                ("Unsaved edits. Save, revert, or repeat to discard.", true)
            }
            None if self.scene_dirty() => {
                match scene_candidate(&self.scene_fields(), self.state.duration) {
                    Ok(_) if self.scene_editing() => {
                        ("Ready to save. Press Enter or Save changes.", false)
                    }
                    Ok(_) => ("Ready to add. Press Enter or Add marker.", false),
                    Err((_, why)) => (why, true),
                }
            }
            None => ("Tip: Use now copies the current playback position.", false),
        }
    }

    pub(super) fn scene_can_replace_draft(&mut self) -> bool {
        if self.scene_dirty() {
            self.scene_note(SceneNotice::Error("Save or revert this draft first."));
            return false;
        }
        true
    }

    pub(super) fn scene_can_leave(&mut self) -> bool {
        if self.scene_removing() {
            self.viewing.scene_notice = None;
            self.layout_tool();
            return false;
        }
        if !self.scene_dirty() {
            return true;
        }
        if self.viewing.scene_notice == Some(SceneNotice::Discard) {
            self.scene_draft(self.viewing.editing);
            return true;
        }
        self.scene_note(SceneNotice::Discard);
        false
    }

    pub(super) fn scene_select(&mut self, item: Option<usize>) {
        if item == self.viewing.editing {
            return;
        }
        if self.scene_can_replace_draft() {
            self.scene_draft(item);
        } else {
            unsafe {
                SendMessageW(
                    self.ctrl(SCENE_ROWS),
                    LB_SETCURSEL,
                    self.viewing.editing.unwrap_or(usize::MAX),
                    0,
                );
            }
        }
    }

    pub(super) fn scene_changed(&mut self) {
        if self.drawer == Drawer::Scenes {
            self.viewing.scene_notice = None;
            self.layout_tool();
        }
    }

    pub(super) fn scene_local_action(&mut self, id: usize) -> bool {
        if self.drawer != Drawer::Scenes || !self.local_viewing() {
            return false;
        }
        match id {
            SCENE_NEW => {
                if self.scene_can_replace_draft() {
                    self.scene_draft(None);
                    unsafe {
                        SetFocus(self.ctrl(SCENE_LABEL));
                    }
                }
            }
            SCENE_REVERT_DRAFT => {
                self.scene_draft(self.viewing.editing);
                self.scene_note(SceneNotice::Info(
                    "Draft reverted. Saved markers are unchanged.",
                ));
                unsafe {
                    SetFocus(self.ctrl(SCENE_LABEL));
                }
            }
            SCENE_IMPORT_BUTTON => return !self.scene_can_replace_draft(),
            SCENE_PREVIEW_START => self.scene_preview(SCENE_FROM),
            SCENE_TARGET_NOW => self.scene_now(SCENE_TARGET),
            SCENE_PREVIEW_TARGET => self.scene_preview(SCENE_TARGET),
            _ => return false,
        }
        true
    }

    fn scene_preview(&mut self, id: usize) {
        let Some(at) =
            core::parse_time(&text(self.ctrl(id))).filter(|&at| at < self.state.duration - 0.1)
        else {
            self.scene_note(SceneNotice::Error(
                "Enter a valid time in this video before previewing.",
            ));
            unsafe {
                SetFocus(self.ctrl(id));
            }
            return;
        };
        if (self.protect_seek(at) - at).abs() > 0.001 {
            self.scene_note(SceneNotice::Error(
                "Auto-skip protects this frame. Change warning mode first.",
            ));
            return;
        }
        self.pause_for_review();
        self.seek(at);
        self.scene_note(SceneNotice::Info(
            "Previewing a paused frame. No marker was changed.",
        ));
    }

    fn embedded_credits(&self) -> Option<Range> {
        let (start, end, label) = crate::chapter_meta::closing(
            &self.info.chapters,
            self.state.duration,
            self.info.chapter_boundaries_reliable,
        )?;
        Some(Range {
            kind: Kind::Action,
            start,
            end,
            label: label.to_owned(),
            action: None,
        })
    }

    fn embedded_intro(&self) -> Option<Range> {
        viewing::chapter_intro(
            &self.info.chapters,
            self.state.duration,
            self.info.chapter_boundaries_reliable,
        )
    }

    pub(super) fn explicit_intro(&self) -> bool {
        self.viewing.ranges.iter().any(|m| m.kind == Kind::Intro) || self.embedded_intro().is_some()
    }

    pub(super) fn is_intro_review_open(&self, start: f64, end: f64) -> bool {
        if self.drawer != Drawer::Scenes || self.scene_editing() || self.scene_kind() != Kind::Intro
        {
            return false;
        }
        let draft = self.scene_fields();
        draft.start == stamp(start, true) && draft.end == stamp(end, true)
    }

    pub(super) fn set_intro_draft(&mut self, range: Option<(f64, f64)>) -> bool {
        if !self.local_viewing() || !self.scene_can_replace_draft() {
            return false;
        }
        self.scene_begin();
        if self.drawer != Drawer::Scenes {
            return false;
        }
        self.scene_draft(None);
        self.viewing.editing_kind = Kind::Intro;
        unsafe {
            SetWindowTextW(self.ctrl(SCENE_LABEL), w!("Intro"));
            if let Some((start, end)) = range {
                SetWindowTextW(self.ctrl(SCENE_FROM), wide(&stamp(start, true)).as_ptr());
                SetWindowTextW(self.ctrl(SCENE_UNTIL), wide(&stamp(end, true)).as_ptr());
            }
            SetFocus(self.ctrl(SCENE_FROM));
        }
        self.scene_changed();
        if range.is_some() {
            self.scene_note(SceneNotice::Info(
                "Suggested range. Preview or adjust before saving.",
            ));
        }
        true
    }

    pub(super) fn scene_begin(&mut self) {
        if self.local_viewing() {
            self.scene_initialize();
            let needs_focus = self.drawer != Drawer::Scenes;
            self.open_tool(Drawer::Scenes);
            if needs_focus {
                self.scene_draft(None);
            }
        }
    }

    pub(super) fn scene_draft(&mut self, item: Option<usize>) {
        if self.drawer != Drawer::Scenes {
            return;
        }
        let original = item.and_then(|i| self.viewing.ranges.get(i)).cloned();
        self.viewing.editing = item.filter(|_| original.is_some());
        self.viewing.editing_kind = original.as_ref().map_or(Kind::Warning, |v| v.kind);
        self.viewing.scene_notice = None;
        let max = (self.state.duration - 0.12).max(0.);
        let start = self.state.position.min((max - 0.25).max(0.));
        let end = (start + 3.).min(max);
        let jump = original
            .as_ref()
            .and_then(|v| v.action)
            .map_or(String::new(), |MarkerAction::Jump { to }| stamp(to, true));
        let (label, a, b) =
            original.map_or((String::new(), start, end), |v| (v.label, v.start, v.end));
        unsafe {
            for (id, value) in [
                (SCENE_LABEL, label),
                (SCENE_FROM, stamp(a, true)),
                (SCENE_UNTIL, stamp(b, true)),
                (SCENE_TARGET, jump),
            ] {
                SetWindowTextW(self.ctrl(id), wide(&value).as_ptr());
            }
            let list = self.ctrl(SCENE_ROWS);
            let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LB_RESETCONTENT, 0, 0);
            for row in &self.viewing.ranges {
                let label = format!(
                    "{}: {} to {}, {}",
                    row.kind.label(),
                    stamp(row.start, true),
                    stamp(row.end, true),
                    row.label
                );
                SendMessageW(list, LB_ADDSTRING, 0, wide(&label).as_ptr() as _);
            }
            SendMessageW(
                list,
                LB_SETCURSEL,
                self.viewing.editing.unwrap_or(usize::MAX),
                0,
            );
            let first = self.viewing.editing.map_or(top, |row| {
                if row < top {
                    row
                } else if row >= top + 2 {
                    row.saturating_sub(1)
                } else {
                    top
                }
            });
            if first < self.viewing.ranges.len() {
                SendMessageW(list, LB_SETTOPINDEX, first, 0);
            }
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            InvalidateRect(list, null(), 0);
        }
        self.viewing.draft_base = Some(self.scene_fields());
        self.layout_tool();
    }

    pub(super) fn scene_choose_kind(&mut self, kind: Kind) {
        if self.drawer == Drawer::Scenes && self.local_viewing() {
            self.viewing.editing_kind = kind;
            self.scene_changed();
        }
    }

    pub(super) fn scene_now(&mut self, id: usize) {
        if self.drawer == Drawer::Scenes && self.local_viewing() {
            unsafe {
                SetWindowTextW(
                    self.ctrl(id),
                    wide(&stamp(self.state.position, true)).as_ptr(),
                );
            }
            self.scene_changed();
        }
    }

    pub(super) fn scene_save(&mut self, remove: bool) {
        if self.drawer != Drawer::Scenes || !self.local_viewing() {
            return;
        }
        self.scene_initialize();
        let mut next = self.viewing.ranges.clone();
        let mut picked = None;
        if remove {
            let Some(i) = self.viewing.editing.filter(|&i| i < next.len()) else {
                return;
            };
            if !self.scene_can_replace_draft() {
                return;
            }
            if !self.scene_removing() {
                self.scene_note(SceneNotice::Remove);
                return;
            }
            next.remove(i);
        } else {
            if self.scene_editing() && !self.scene_dirty() {
                return;
            }
            let candidate = match scene_candidate(&self.scene_fields(), self.state.duration) {
                Ok(candidate) => candidate,
                Err((id, why)) => {
                    self.scene_note(SceneNotice::Error(why));
                    unsafe {
                        SetFocus(self.ctrl(id));
                    }
                    return;
                }
            };
            if let Some(row) = self.viewing.editing.and_then(|i| next.get_mut(i)) {
                *row = candidate.clone();
            } else {
                next.push(candidate.clone());
            }
            picked = Some(candidate);
        }
        let next = match viewing::validate_ranges(next, self.state.duration) {
            Ok(next) => next,
            Err(why) => {
                self.scene_note(SceneNotice::Error(why));
                return;
            }
        };
        let mut permanent = false;
        if let Some((key, old)) = &self.viewing.saved_scenes {
            if self.playing_scenefile().as_ref() != Some(key) {
                self.scene_note(SceneNotice::Error(
                    "This file changed. Reopen it before saving scene markers.",
                ));
                return;
            }
            if key.replace(old, &next, self.state.duration).is_err() {
                self.scene_note(SceneNotice::Error(
                    "Save failed. Your edits are still here.",
                ));
                return;
            }
            self.viewing.saved_scenes = Some((key.clone(), next.clone()));
            permanent = true;
        }
        self.viewing.ranges = next;
        self.viewing.level = Warnings::Off;
        self.scene_invalidate();
        let row = picked.and_then(|r| self.viewing.ranges.iter().position(|v| *v == r));
        self.scene_draft(row);
        self.update_scene_cue();
        self.notify(match (remove, permanent) {
            (true, true) => "Scene marker removed from this video.",
            (false, true) => {
                "Saved this video's markers. Warnings are off until you choose a mode."
            }
            (true, false) => "Scene marker removed for this session.",
            (false, false) => "Saved for this session only. Export to keep a copy.",
        });
    }

    pub(super) fn scene_export(&mut self) {
        if !self.local_viewing() || !self.has_scene_ranges() {
            return;
        }
        match viewing::encode_ranges(&self.viewing.ranges, self.state.duration) {
            Ok(bytes) => match workspace::save("Scene-markers", "fio-scenes.json", &bytes) {
                Ok(file) => self.notify(format!(
                    "Exported to Fio Exports: {}",
                    file.file_name().unwrap_or_default().to_string_lossy()
                )),
                Err(_) => self.notify("Couldn't export scenes. No marker edits were lost."),
            },
            Err(why) => self.notify(why),
        }
    }

    pub(super) fn has_warning_ranges(&self) -> bool {
        self.viewing.ranges.iter().any(|r| r.kind == Kind::Warning)
    }

    pub(super) fn has_scene_ranges(&self) -> bool {
        !self.viewing.ranges.is_empty()
    }

    pub(super) fn unload_scene_ranges(&mut self) {
        if !self.scene_can_replace_draft() {
            return;
        }
        self.viewing.ranges.clear();
        self.viewing.level = Warnings::Off;
        self.viewing.skipping = None;
        self.viewing.dismissal = None;
        self.scene_invalidate();
        self.scene_draft(None);
        self.update_scene_cue();
        self.notify("Markers hidden for this session. Saved markers were not deleted.");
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
        if !self.local_viewing() || !self.has_warning_ranges() {
            return;
        }
        self.viewing.level = mode;
        self.viewing.skipping = None;
        self.viewing.dismissal = None;
        self.preview_cancel(false);
        self.update_scene_cue();
        self.notify(format!(
            "Scene warnings: {}. Only marked ranges are used.",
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
        self.scene_initialize();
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
                    credits: false,
                });
            } else if let Some(r) = self.viewing.ranges.iter().find(|r| {
                r.kind == Kind::Action
                    && self.viewing.dismissal.as_ref() != Some(r)
                    && (r.start..r.end).contains(&at)
            }) {
                cue = Some(Cue {
                    range: r.clone(),
                    from_chapter: false,
                    credits: false,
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
                    credits: false,
                });
            } else if !self.viewing.ranges.iter().any(|r| r.kind == Kind::Intro)
                && let Some(r) = self.embedded_intro()
                && (r.start..r.end).contains(&at)
            {
                cue = Some(Cue {
                    range: r,
                    from_chapter: true,
                    credits: false,
                });
            } else if let Some(r) = self.embedded_credits()
                && self.viewing.dismissal.as_ref() != Some(&r)
                && (r.start..r.end).contains(&at)
                && (r.end < self.state.duration - 1.
                    || self.queue.step(1, self.queue_repeat).is_some())
            {
                cue = Some(Cue {
                    range: r,
                    from_chapter: true,
                    credits: true,
                });
            }
        }
        if cue != self.viewing.cue {
            // Preferences › Advanced: run past an intro that playback just
            // reached, once per file, so going back to it plays it.
            if self.settings.skip_intros
                && !self.viewing.auto_skipped
                && !self.state.paused
                && let Some(c) = cue.as_ref()
                && !c.credits
                && c.range.kind == Kind::Intro
                && at < c.range.start + 2.0
                && self.viewing.dismissal.as_ref() != Some(&c.range)
            {
                let range = c.range.clone();
                let from_chapter = c.from_chapter;
                self.viewing.auto_skipped = true;
                self.viewing.dismissal = Some(range.clone());
                self.skip_scene_range(range, from_chapter);
                return;
            }
            self.viewing.cue = cue;
            self.layout_scene_cue();
        }
    }

    /// Preferences › Advanced: go past closing credits playback just
    /// reached, once per file. True once another file is opening.
    pub(super) fn skip_credits(&mut self) -> bool {
        if !self.settings.skip_credits
            || self.viewing.credits_skipped
            || self.state.paused
            || self.repeat
            || self.sleep.at_end
            || !self.local_viewing()
        {
            return false;
        }
        let at = self.state.position;
        let Some(credits) = self
            .embedded_credits()
            .filter(|r| (r.start..r.start + 2.).contains(&at))
        else {
            return false;
        };
        if credits.end < self.state.duration - 1. {
            self.viewing.credits_skipped = true;
            self.seek(credits.end);
            self.notify("Skipped the credits.");
            false
        } else if self.settings.auto_next && self.queue_neighbor(1).is_some() {
            self.viewing.credits_skipped = true;
            self.finish_at_credits()
        } else {
            false
        }
    }
    /// Next file from the closing credits. This one is finished, so it does
    /// not come back at its credits next time.
    fn finish_at_credits(&mut self) -> bool {
        let before = self.source_generation;
        let at = std::mem::replace(&mut self.state.position, self.state.duration);
        self.advance_queue(0);
        if self.source_generation == before {
            self.state.position = at;
            return false;
        }
        true
    }

    pub(super) fn select_scene_cue(&mut self, skip: bool) {
        if !self.local_viewing() {
            return;
        }
        if let Some(cue) = self.viewing.cue.clone() {
            if cue.credits {
                self.viewing.dismissal = Some(cue.range.clone());
                self.viewing.cue = None;
                self.layout_scene_cue();
                if !skip {
                    return;
                }
                if cue.range.end < self.state.duration - 1. {
                    self.seek(cue.range.end);
                    self.notify("Skipped the credits.");
                } else {
                    self.finish_at_credits();
                }
                return;
            }
            match (skip, cue.range.action) {
                (true, Some(MarkerAction::Jump { to }))
                    if (0.0..self.state.duration - 0.1).contains(&to) =>
                {
                    self.viewing.dismissal = Some(cue.range);
                    self.viewing.cue = None;
                    self.layout_scene_cue();
                    self.seek(to);
                    self.notify(format!("Jumped to scene at {}.", stamp(to, false)));
                }
                (true, None) => self.skip_scene_range(cue.range, cue.from_chapter),
                (false, _) if cue.range.kind != Kind::Intro => {
                    self.viewing.dismissal = Some(cue.range);
                    self.update_scene_cue();
                }
                _ => {}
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
                let manual = cue.range.kind == Kind::Action || cue.credits;
                let (left, top, width, _) = self.picture_frame();
                let total = (width - 24).clamp(150, if warning || manual { 504 } else { 224 });
                let x = (left + width - total - 12).max(8);
                let y = top + 16;
                let action = if cue.credits {
                    if cue.range.end < self.state.duration - 1. {
                        format!("Skip credits     {}", stamp(cue.range.end, false))
                    } else {
                        "Next episode".into()
                    }
                } else if let Some(MarkerAction::Jump { to }) = cue.range.action {
                    format!("Jump to {}  ·  {}", stamp(to, false), cue.range.label)
                } else if warning {
                    format!("Warning: {}  ·  Skip scene", cue.range.label)
                } else {
                    format!("Skip intro     {}", stamp(cue.range.end, false))
                };
                let more =
                    if (manual || warning && self.viewing.level == Warnings::Ask) && total >= 240 {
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
                    self.name(SCENE_CONTINUE, if manual { "Dismiss" } else { "Continue" });
                    self.show(SCENE_CONTINUE, x + total - more, y, more, 46, true);
                } else {
                    ShowWindow(dismiss, SW_HIDE);
                }
                for ctrl in [skip, dismiss] {
                    if IsWindowVisible(ctrl) != 0 {
                        let mut client = RECT::default();
                        GetClientRect(ctrl, &mut client);
                        let clip = crate::chrome::rounded_region(
                            client.right,
                            client.bottom,
                            crate::chrome::overlay_radius(self.dpi),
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

#[cfg(test)]
mod scene_editor_tests {
    use super::*;

    fn draft(kind: Kind) -> SceneDraft {
        SceneDraft {
            label: "  An old friend  ".into(),
            start: "00:04.000".into(),
            end: "00:07.500".into(),
            target: "00:09.125".into(),
            kind,
        }
    }

    #[test]
    fn candidate_keeps_marker_kind_and_never_accepts_a_url_action() {
        let action = scene_candidate(&draft(Kind::Action), 18.0).unwrap();
        assert_eq!(action.action, Some(MarkerAction::Jump { to: 9.125 }));
        assert_eq!(action.label, "An old friend");
        assert_eq!(action.start, 4.0);
        assert_eq!(action.end, 7.5);
        for kind in [Kind::Warning, Kind::Intro] {
            let mut values = draft(kind);
            values.target = "https://example.invalid".into();
            assert_eq!(scene_candidate(&values, 18.0).unwrap().action, None);
        }
    }

    #[test]
    fn errors_label_exact_field_without_replacing_the_draft() {
        let original = draft(Kind::Action);
        for (field, invalid, edit) in [
            (SCENE_LABEL, " ", 0),
            (SCENE_FROM, "NaN", 1),
            (SCENE_UNTIL, "4.050", 2),
            (SCENE_UNTIL, "19.0", 2),
            (SCENE_TARGET, "00:06.000", 3),
            (SCENE_TARGET, "https://example.invalid", 3),
        ] {
            let mut bad = original.clone();
            match edit {
                0 => &mut bad.label,
                1 => &mut bad.start,
                2 => &mut bad.end,
                _ => &mut bad.target,
            }
            .clone_from(&invalid.to_owned());
            let snapshot = bad.clone();
            assert_eq!(scene_candidate(&bad, 18.0).unwrap_err().0, field);
            assert_eq!(snapshot, bad);
        }
    }
}

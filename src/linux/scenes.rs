//! Scene markers for the GTK shell, in the same JSON format as Windows.
//! A marker is a local annotation for this exact file, not a content
//! detector: warnings stay off until the viewer picks a mode, and a manual
//! jump only moves when its button is pressed.
use super::{
    Desktop, Source,
    model::{self, clock},
};
use crate::viewing::{self, Kind, MarkerAction, Range, Warnings};
use std::path::{Path, PathBuf};

/// Leave a range a moment before its end so a skip can't land inside it.
const EDGE: f64 = 0.25;

#[derive(Default)]
pub(super) struct Scenes {
    ranges: Vec<Range>,
    /// Session overlay. Never feed these rows to the persistent writer
    /// unless the user explicitly chooses Replace.
    preview: Option<Preview>,
    store: Option<PathBuf>,
    /// The file as last read or written here.
    stored: Option<Vec<u8>>,
    /// Markers were read for the open file.
    read: bool,
    /// The saved file could not be read; keep it aside before saving.
    unread: bool,
    mode: Warnings,
    start: Option<f64>,
    /// The warning that was skipped automatically; not again until left.
    skipped: Option<usize>,
    note: String,
}

struct Preview {
    ranges: Vec<Range>,
    mode: Warnings,
}

impl Scenes {
    fn preview(&mut self, ranges: Vec<Range>) {
        self.preview = Some(Preview {
            ranges,
            mode: Warnings::Off,
        });
        self.skipped = None;
    }

    fn visible(&self) -> (&[Range], Warnings) {
        match &self.preview {
            Some(p) => (&p.ranges, p.mode),
            None => (&self.ranges, self.mode),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cue {
    /// Offer a Skip scene button that seeks to the end.
    Ask(f64),
    /// Seek to the end now, once per visit of marker `usize`.
    Skip(usize, f64),
    /// Offer a button that jumps to a chosen time.
    Jump(f64),
}

pub(super) fn mode_from(i: u8) -> Warnings {
    match i {
        1 => Warnings::Ask,
        2 => Warnings::Skip,
        _ => Warnings::Off,
    }
}

fn mode_index(mode: Warnings) -> u8 {
    match mode {
        Warnings::Off => 0,
        Warnings::Ask => 1,
        Warnings::Skip => 2,
    }
}

pub(super) fn cue(ranges: &[Range], mode: Warnings, at: f64) -> Option<Cue> {
    ranges
        .iter()
        .enumerate()
        .filter(|(_, r)| at >= r.start && at < r.end - EDGE)
        .find_map(|(i, r)| match (r.kind, mode, r.action) {
            (Kind::Warning, Warnings::Ask, _) => Some(Cue::Ask(r.end)),
            (Kind::Warning, Warnings::Skip, _) => Some(Cue::Skip(i, r.end)),
            (Kind::Action, _, Some(MarkerAction::Jump { to })) => Some(Cue::Jump(to)),
            _ => None,
        })
}

fn row_label(r: &Range) -> String {
    let kind = match r.kind {
        Kind::Action => match r.action {
            Some(MarkerAction::Jump { to }) => format!("Jump to {}", clock(to)),
            None => "Manual jump".into(),
        },
        kind => kind.label().into(),
    };
    format!(
        "{}–{}  ·  {kind}  ·  {}",
        clock(r.start),
        clock(r.end),
        r.label
    )
}

/// Intro ranges replace one another; other markers are kept.
fn with_intro(ranges: &[Range], intro: Option<(f64, f64)>) -> Vec<Range> {
    let mut next: Vec<Range> = ranges
        .iter()
        .filter(|r| r.kind != Kind::Intro)
        .cloned()
        .collect();
    if let Some((start, end)) = intro {
        next.push(Range {
            kind: Kind::Intro,
            start,
            end,
            label: "Intro".into(),
            action: None,
        });
    }
    next
}

impl Desktop {
    fn scene_file(&self) -> Option<&Path> {
        match &self.source {
            Some(Source::File(path)) => Some(path),
            _ => None,
        }
    }

    pub(super) fn scenes_init(&mut self) {
        self.scenes.mode = mode_from(model::scene_warnings(self.private));
        self.ui.choices(
            "scene_warnings",
            &["Off", "Warn and let me skip", "Skip automatically"],
            Some(mode_index(self.scenes.mode).into()),
        );
        self.scenes_ui();
    }

    /// A new source starts with no markers until its own are read.
    pub(super) fn scenes_forget(&mut self) {
        let mode = self.scenes.mode;
        self.scenes = Scenes {
            mode,
            ..Default::default()
        };
        self.scenes_ui();
    }

    /// Read this file's markers once its length is known.
    pub(super) fn scenes_load(&mut self) {
        if self.scenes.read || !self.loaded || !self.duration.is_finite() || self.duration <= 0. {
            return;
        }
        let Some(file) = self.scene_file().map(Path::to_path_buf) else {
            return;
        };
        self.scenes.read = true;
        self.scenes.store = model::scenes_path(&file, self.private);
        if let Some(store) = &self.scenes.store
            && store.exists()
        {
            self.scenes.stored = std::fs::read(store).ok();
            match viewing::read_ranges(store, self.duration) {
                Ok(ranges) => self.scenes.ranges = ranges,
                Err(why) => {
                    self.scenes.note = why.into();
                    self.scenes.unread = true;
                }
            }
        }
        let intro = self
            .scenes
            .ranges
            .iter()
            .find(|r| r.kind == Kind::Intro)
            .map(|r| (r.start, r.end));
        if intro.is_some() {
            self.intro_restore(intro);
        }
        self.scenes_ui();
    }

    /// The skip button's target and label for the current position, after
    /// any automatic skip has run.
    pub(super) fn scene_cue(&mut self) -> Result<Option<(f64, String)>, String> {
        let (ranges, mode) = self.scenes.visible();
        // Preview intros are manual, even with automatic intro skipping on.
        if self.scenes.preview.is_some()
            && let Some(intro) = ranges.iter().find(|r| {
                r.kind == Kind::Intro && r.start <= self.position && self.position < r.end - EDGE
            })
        {
            return Ok(Some((intro.end, "Skip preview intro".into())));
        }
        let found = cue(ranges, mode, self.position);
        if !matches!(found, Some(Cue::Skip(..))) {
            self.scenes.skipped = None;
        }
        Ok(match found {
            Some(Cue::Ask(end)) => Some((end, "Skip scene".into())),
            Some(Cue::Jump(to)) => Some((to, format!("Jump to {}", clock(to)))),
            Some(Cue::Skip(i, end)) => {
                if self.scenes.skipped != Some(i) {
                    self.scenes.skipped = Some(i);
                    self.seek(end)?;
                    self.toast("Skipped a marked scene.");
                }
                None
            }
            None => None,
        })
    }

    /// Validate, then keep for this file. Private playback keeps markers for
    /// the session only.
    fn scenes_replace(&mut self, next: Vec<Range>) -> Result<(), String> {
        let ranges = viewing::validate_ranges(next, self.duration)?;
        if let Some(store) = &self.scenes.store {
            let bytes = viewing::encode_ranges(&ranges, self.duration)?;
            let failed = "Could not save scene markers. Nothing changed.";
            // Two windows can show the same file: never drop the other's.
            let now = std::fs::read(store).ok();
            if now.is_some()
                && now != self.scenes.stored
                && let Ok(newer) = viewing::read_ranges(store, self.duration)
            {
                self.scenes.ranges = newer;
                self.scenes.stored = now;
                self.scenes.unread = false;
                self.scenes_ui();
                return Err("Markers changed in another Fio window. Try again.".into());
            }
            let aside = store.with_extension("unread.json");
            if self.scenes.unread {
                std::fs::rename(store, &aside).map_err(|_| failed)?;
            }
            model::write_private(store, &bytes).map_err(|_| failed)?;
            self.scenes.stored = Some(bytes);
            self.scenes.note.clear();
            if std::mem::take(&mut self.scenes.unread) {
                self.scenes.note =
                    format!("Unreadable earlier markers kept in {}", aside.display());
            }
        } else {
            self.scenes.note = "Private playback: markers last until this file closes.".into();
        }
        self.scenes.ranges = ranges;
        self.scenes.skipped = None;
        self.scenes_ui();
        Ok(())
    }

    /// Accepting or forgetting an intro updates the saved Intro marker.
    pub(super) fn scenes_set_intro(&mut self, intro: Option<(f64, f64)>) {
        if !self.scenes.read {
            return;
        }
        // Changing the saved intro is an edit of the original marker set.
        if self.scenes.preview.take().is_some() {
            self.toast("Marker preview cancelled to edit the saved intro.");
        }
        let next = with_intro(&self.scenes.ranges, intro);
        if let Err(why) = self.scenes_replace(next) {
            self.scenes.note = why;
            self.scenes_ui();
        }
    }

    pub(super) fn scenes_mark_start(&mut self) {
        if self.scenes.read && self.can_seek() {
            self.scenes.start = Some(self.position);
            self.scenes_ui();
        }
    }

    pub(super) fn scenes_mark_end(&mut self) -> Result<(), String> {
        let Some(begin) = self.scenes.start else {
            return Err("Choose Mark start first.".into());
        };
        let (start, end) = if self.position >= begin {
            (begin, self.position)
        } else {
            (self.position, begin)
        };
        let name = self.ui.entry("scene_name");
        let label = viewing::scrub_text(&name);
        let mut next = self.scenes.ranges.clone();
        next.push(Range {
            kind: Kind::Warning,
            start,
            end,
            label: if label.is_empty() {
                "Marked scene".into()
            } else {
                label
            },
            action: None,
        });
        self.scenes_replace(next)?;
        self.scenes.start = None;
        self.ui.clear_entry("scene_name");
        self.scenes_ui();
        self.toast("Scene marker added.");
        Ok(())
    }

    pub(super) fn scenes_remove(&mut self) -> Result<(), String> {
        let Some(i) = self
            .ui
            .selection("scene_list")
            .filter(|&i| i < self.scenes.ranges.len())
        else {
            return Ok(());
        };
        let mut next = self.scenes.ranges.clone();
        let removed = next.remove(i);
        self.scenes_replace(next)?;
        if removed.kind == Kind::Intro {
            self.intro_restore(None);
        }
        Ok(())
    }

    pub(super) fn scenes_go(&mut self) -> Result<(), String> {
        if let Some(r) = self
            .ui
            .selection("scene_list")
            .and_then(|i| self.scenes.visible().0.get(i))
        {
            let at = r.start;
            self.seek(at)?;
        }
        Ok(())
    }

    pub(super) fn scenes_mode(&mut self, i: usize) {
        let mode = mode_from(i.min(2) as u8);
        if let Some(preview) = &mut self.scenes.preview {
            preview.mode = mode;
            self.scenes.skipped = None;
            return;
        }
        if mode != self.scenes.mode {
            self.scenes.mode = mode;
            self.scenes.skipped = None;
            if model::save_scene_warnings(self.private, mode_index(mode)).is_err() {
                self.toast("Changed for this session. Could not save the preference.");
            }
        }
    }

    pub(super) fn scenes_previewing(&self) -> bool {
        self.scenes.preview.is_some()
    }

    /// Import for this file only. Leaving the popover keeps the preview
    /// active, while changing files or Cancel discards it.
    pub(super) fn scenes_import(&mut self, path: &Path) -> Result<(), String> {
        if !self.scenes.read {
            return Err("Open a local video with a known length first.".into());
        }
        let ranges = viewing::read_ranges(path, self.duration)?;
        self.scenes.preview(ranges);
        self.scenes_ui();
        self.ui.page("marks", "scenes");
        self.ui.pop("marks");
        Ok(())
    }

    pub(super) fn scenes_cancel(&mut self) {
        self.scenes.preview = None;
        self.scenes.skipped = None;
        self.scenes_ui();
    }

    pub(super) fn scenes_accept(&mut self) -> Result<(), String> {
        let Some(preview) = self.scenes.preview.take() else {
            return Ok(());
        };
        let ranges = &preview.ranges;
        let intro = ranges
            .iter()
            .find(|r| r.kind == Kind::Intro)
            .map(|r| (r.start, r.end));
        let count = ranges.len();
        if let Err(why) = self.scenes_replace(ranges.clone()) {
            self.scenes.preview = Some(preview);
            self.scenes_ui();
            return Err(why);
        }
        // Warnings were off for the preview only. The viewer's own choice
        // goes for this file and the next ones, as it did before.
        self.scenes.start = None;
        self.ui.clear_entry("scene_name");
        self.scenes_ui();
        self.intro_restore(intro);
        self.toast(&format!(
            "Imported {}.",
            super::model::count(count, "scene marker", "scene markers")
        ));
        Ok(())
    }

    /// Shareable JSON without the media path.
    pub(super) fn scenes_export(&mut self, path: &Path) -> Result<(), String> {
        if !path.is_absolute() {
            return Err("Choose a local folder.".into());
        }
        let path = model::save_name(path, "json")?;
        let bytes = viewing::encode_ranges(self.scenes.visible().0, self.duration)?;
        std::fs::write(path, bytes).map_err(|_| "Could not export scene markers.")?;
        self.toast("Scene markers exported.");
        Ok(())
    }

    pub(super) fn scenes_ui(&self) {
        let ready = self.scenes.read;
        let preview = self.scenes_previewing();
        let (ranges, mode) = self.scenes.visible();
        let rows: Vec<String> = ranges.iter().map(row_label).collect();
        self.ui.choose("scene_warnings", mode_index(mode).into());
        self.ui.show("scene_preview", preview);
        for id in ["scene_name", "scene_edit", "scene_remove", "scene_import"] {
            self.ui.show(id, !preview);
        }
        if preview {
            self.ui.label(
                "scene_summary",
                &format!(
                    "Previewing {} for this file. Replace will overwrite {}.",
                    model::count(ranges.len(), "marker", "markers"),
                    model::count(
                        self.scenes.ranges.len(),
                        "existing marker",
                        "existing markers"
                    )
                ),
            );
        }
        let empty = rows.is_empty();
        self.ui.choices(
            "scene_list",
            &if empty {
                vec!["No scene markers".to_string()]
            } else {
                rows
            },
            Some(0),
        );
        for id in ["scene_list", "scene_go", "scene_remove", "scene_export"] {
            self.ui.enable(id, ready && !empty);
        }
        for id in ["scene_start", "scene_name", "scene_import"] {
            self.ui.enable(id, ready);
        }
        self.ui
            .enable("scene_end", ready && self.scenes.start.is_some());
        self.ui.button_label(
            "scene_start",
            &match self.scenes.start {
                Some(at) => format!("Start {}", clock(at)),
                None => "Mark start".into(),
            },
        );
        let note = if !ready && self.loaded {
            "Scene markers need a local file."
        } else {
            &self.scenes.note
        };
        self.ui.label("scene_note", note);
        self.ui.show("scene_note", !note.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(kind: Kind, start: f64, end: f64, action: Option<MarkerAction>) -> Range {
        Range {
            kind,
            start,
            end,
            label: "x".into(),
            action,
        }
    }

    #[test]
    fn preview_never_replaces_saved_rows_or_inherits_auto_skip() {
        let mut scenes = Scenes {
            ranges: vec![range(Kind::Intro, 5., 40., None)],
            mode: Warnings::Skip,
            stored: Some(vec![1, 2, 3]),
            ..Default::default()
        };
        scenes.preview(vec![range(Kind::Warning, 5., 40., None)]);
        let (ranges, mode) = scenes.visible();
        assert_eq!(ranges[0].kind, Kind::Warning);
        assert_eq!(cue(ranges, mode, 10.), None);
        scenes.preview(vec![]);
        assert!(scenes.visible().0.is_empty());
        scenes.preview = None;
        assert_eq!(scenes.visible().0[0].kind, Kind::Intro);
        assert_eq!(scenes.visible().1, Warnings::Skip);
        assert_eq!(scenes.stored, Some(vec![1, 2, 3]));
    }

    #[test]
    fn warnings_follow_the_chosen_mode_and_jumps_wait_for_a_press() {
        let ranges = [
            range(Kind::Intro, 5., 40., None),
            range(Kind::Warning, 60., 90., None),
            range(
                Kind::Action,
                100.,
                110.,
                Some(MarkerAction::Jump { to: 300. }),
            ),
        ];
        assert_eq!(cue(&ranges, Warnings::Off, 70.), None);
        assert_eq!(cue(&ranges, Warnings::Ask, 70.), Some(Cue::Ask(90.)));
        assert_eq!(cue(&ranges, Warnings::Skip, 70.), Some(Cue::Skip(1, 90.)));
        assert_eq!(cue(&ranges, Warnings::Skip, 89.9), None);
        assert_eq!(cue(&ranges, Warnings::Ask, 20.), None);
        assert_eq!(cue(&ranges, Warnings::Off, 105.), Some(Cue::Jump(300.)));
        assert_eq!(cue(&ranges, Warnings::Ask, 50.), None);
    }

    #[test]
    fn one_intro_marker_and_readable_rows() {
        let ranges = vec![
            range(Kind::Intro, 5., 40., None),
            range(Kind::Warning, 60., 90., None),
        ];
        let next = with_intro(&ranges, Some((7., 41.)));
        assert_eq!(next.len(), 2);
        assert!(next.iter().any(|r| r.kind == Kind::Intro && r.start == 7.));
        assert_eq!(with_intro(&ranges, None).len(), 1);
        assert_eq!(row_label(&ranges[1]), "01:00–01:30  ·  Warning  ·  x");
        let jump = range(Kind::Action, 1., 2., Some(MarkerAction::Jump { to: 61. }));
        assert_eq!(row_label(&jump), "00:01–00:02  ·  Jump to 01:01  ·  x");
    }

    #[test]
    fn modes_round_trip() {
        for i in 0..3 {
            assert_eq!(mode_index(mode_from(i)), i);
        }
        assert_eq!(mode_from(9), Warnings::Off);
    }
}

//! Timecoded review notes, as on Windows: kept in memory per file until the
//! viewer exports them as Markdown.
use super::Desktop;
use crate::review_notes::{Note, export_notes, stamp};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Notes {
    by_file: HashMap<PathBuf, Vec<Note>>,
    /// In-memory only. The timestamp belongs to the start of an edit.
    drafts: HashMap<PathBuf, Draft>,
    /// Files whose notes are unchanged since their last export.
    exported: HashSet<PathBuf>,
}

struct Draft {
    at: f64,
    text: String,
    // Only one draft per file. Removing any row is disabled during an edit.
    editing: Option<usize>,
}

impl Notes {
    fn begin(&mut self, file: PathBuf, at: f64) {
        self.drafts.entry(file).or_insert_with(|| Draft {
            at,
            text: String::new(),
            editing: None,
        });
    }

    /// Drops a draft nothing was typed into, so the next note takes the time
    /// it is written at.
    fn drop_empty(&mut self, file: &Path) {
        if self
            .drafts
            .get(file)
            .is_some_and(|d| d.text.is_empty() && d.editing.is_none())
        {
            self.drafts.remove(file);
        }
    }

    fn edit(&mut self, file: PathBuf, i: usize) -> Option<String> {
        if self
            .drafts
            .get(&file)
            .is_some_and(|d| d.editing.is_some() || !d.text.is_empty())
        {
            return None;
        }
        let note = self.by_file.get(&file)?.get(i)?;
        self.drafts.insert(
            file,
            Draft {
                at: note.at,
                text: note.text.clone(),
                editing: Some(i),
            },
        );
        Some(note.text.clone())
    }

    /// Validate before modifying the original or its export status.
    fn submit(&mut self, file: PathBuf, fallback: f64, text: &str) -> Result<usize, &'static str> {
        let draft = self.drafts.get(&file);
        let at = draft.map_or(fallback, |draft| draft.at);
        let editing = draft.and_then(|draft| draft.editing);
        let text = text.trim();
        if text.is_empty() || !at.is_finite() || at < 0. {
            return Err("Type a note first.");
        }
        let at = (at * 1000.).round() / 1000.;
        let notes = self.by_file.entry(file.clone()).or_default();
        if let Some(i) = notes.iter().position(|n| n.at == at && n.text == text) {
            if Some(i) != editing {
                return Err("That note already exists at this time.");
            }
            self.drafts.remove(&file);
            return Ok(i);
        }
        if let Some(i) = editing {
            notes.remove(i);
        }
        let i = notes.partition_point(|n| n.at <= at);
        notes.insert(
            i,
            Note {
                at,
                text: text.to_owned(),
            },
        );
        self.drafts.remove(&file);
        self.exported.remove(&file);
        Ok(i)
    }
}

impl Desktop {
    /// Save the last keystroke before switching away, even if the event
    /// queue still has an entry-change notification pending.
    pub(super) fn note_leave(&mut self) {
        if !self.loaded {
            return;
        }
        self.note_changed();
        self.ui.clear_entry("note_text");
    }

    pub(super) fn note_restore(&self) {
        if let Some(draft) = self.file_path().and_then(|p| self.notes.drafts.get(p)) {
            self.ui.set_entry("note_text", &draft.text);
        }
        if self.ui.showing_marks() {
            self.notes_ui();
        }
    }

    pub(super) fn note_begin(&mut self) {
        if let Some(file) = self.file_path().map(PathBuf::from) {
            if self.ui.entry("note_text").is_empty() && self.editing_note().is_none() {
                self.notes.drafts.remove(&file);
            }
            self.notes.begin(file, self.position);
        }
        self.notes_ui();
        self.ui.pop_note();
    }

    /// The panel is opened for something else: an N pressed earlier and left
    /// without typing must not date the next note.
    pub(super) fn note_unhold(&mut self) {
        if let Some(file) = self.file_path().map(PathBuf::from) {
            self.notes.drop_empty(&file);
        }
    }

    pub(super) fn note_changed(&mut self) {
        let Some(file) = self.file_path().map(PathBuf::from) else {
            return;
        };
        let text = self.ui.entry("note_text");
        if text.is_empty() && self.editing_note().is_none() {
            self.notes.drafts.remove(&file);
        } else {
            self.notes.begin(file.clone(), self.position);
            if let Some(draft) = self.notes.drafts.get_mut(&file) {
                draft.text = text;
            }
        }
        self.note_controls();
    }

    fn editing_note(&self) -> Option<usize> {
        self.notes.drafts.get(self.file_path()?)?.editing
    }

    fn note_controls(&self) {
        let draft = self.file_path().and_then(|p| self.notes.drafts.get(p));
        let editing = self.editing_note().is_some();
        let occupied = editing || draft.is_some_and(|d| !d.text.is_empty());
        let submitted = !self.notes_here().is_empty();
        let file = self.loaded && self.file_path().is_some();
        let heading = draft.map_or_else(
            || "New note".to_owned(),
            |d| {
                let state = if editing { "Editing" } else { "Note at" };
                format!("{state} {}", stamp(d.at, true))
            },
        );
        self.ui.label("notes_heading", &heading);
        self.ui
            .button_label("add_note", if editing { "Update" } else { "Add note" });
        self.ui.enable(
            "add_note",
            file && draft.is_some_and(|d| !d.text.trim().is_empty()),
        );
        self.ui.enable("note_now", file);
        self.ui.enable("note_cancel", draft.is_some());
        self.ui.enable("edit_note", submitted && !occupied);
        self.ui.enable("del_note", submitted && !editing);
        self.ui.enable("export_notes", submitted && !occupied);
        self.ui.label(
            "notes_scope",
            if occupied {
                "Finish or discard this draft before exporting. Drafts disappear when Fio closes."
            } else if self
                .file_path()
                .is_some_and(|p| self.notes.exported.contains(p))
            {
                "All notes for this file exported."
            } else {
                "Export this file’s notes as Markdown to keep a copy."
            },
        );
    }

    pub(super) fn note_edit(&mut self) {
        if let Some(file) = self.file_path().map(PathBuf::from)
            && let Some(i) = self.ui.selection("notes")
            && let Some(text) = self.notes.edit(file, i)
        {
            self.ui.set_entry("note_text", &text);
            self.note_controls();
            self.ui.focus_note();
        }
    }

    pub(super) fn note_now(&mut self) {
        if let Some(file) = self.file_path().map(PathBuf::from) {
            self.notes.begin(file.clone(), self.position);
            if let Some(draft) = self.notes.drafts.get_mut(&file) {
                draft.at = self.position;
            }
            self.note_controls();
        }
    }

    pub(super) fn note_cancel(&mut self) {
        if let Some(file) = self.file_path().map(PathBuf::from) {
            self.notes.drafts.remove(&file);
            self.ui.clear_entry("note_text");
            self.note_controls();
        }
    }

    fn notes_here(&self) -> &[Note] {
        self.file_path()
            .and_then(|p| self.notes.by_file.get(p))
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn notes_ui(&self) {
        self.note_controls();
        let notes = self.notes_here();
        self.ui.label(
            "notes_count",
            &match notes.len() {
                1 => "1 note".to_owned(),
                n => format!("{n} notes"),
            },
        );
        let rows: Vec<String> = if notes.is_empty() {
            vec!["No notes for this file".into()]
        } else {
            notes
                .iter()
                .map(|n| {
                    let mut text: String = n.text.chars().take(40).collect();
                    if text.len() < n.text.len() {
                        text.push('…');
                    }
                    format!("{}  {text}", stamp(n.at, true))
                })
                .collect()
        };
        let keep = self
            .ui
            .selection("notes")
            .filter(|i| *i < notes.len())
            .unwrap_or(notes.len().saturating_sub(1));
        self.ui.choices("notes", &rows, Some(keep));
        let file = self.loaded && self.file_path().is_some();
        self.ui.enable("note_text", file);
        self.ui.enable("lab_note", file);
        for id in ["notes", "jump_note"] {
            self.ui.enable(id, !notes.is_empty());
        }
    }

    pub(super) fn note_add(&mut self) -> Result<(), String> {
        let Some(file) = self.file_path().map(PathBuf::from) else {
            return Err("Notes work on local files.".into());
        };
        let text = self.ui.entry("note_text");
        let editing = self.editing_note().is_some();
        let i = match self.notes.submit(file, self.position, &text) {
            Ok(i) => i,
            Err(reason) => {
                self.ui.label("notes_scope", reason);
                return Ok(());
            }
        };
        self.ui.clear_entry("note_text");
        self.notes_ui();
        self.ui.choose("notes", i);
        // A toast would be obscured by the open notes panel.
        self.ui.label(
            "notes_scope",
            if editing {
                "Note updated. Export to keep a copy."
            } else {
                "Note added. Export to keep a copy."
            },
        );
        Ok(())
    }

    pub(super) fn note_go(&mut self) -> Result<(), String> {
        let Some(at) = self
            .ui
            .selection("notes")
            .and_then(|i| self.notes_here().get(i))
            .map(|n| n.at)
        else {
            return Ok(());
        };
        self.player.set("pause", "yes")?;
        self.seek(at)
    }

    pub(super) fn note_remove(&mut self) {
        if self.editing_note().is_some() {
            return;
        }
        let Some(i) = self.ui.selection("notes") else {
            return;
        };
        if let Some(file) = self.file_path().map(PathBuf::from)
            && let Some(notes) = self.notes.by_file.get_mut(&file)
            && i < notes.len()
        {
            notes.remove(i);
            self.notes.exported.remove(&file);
            self.notes_ui();
        }
    }

    /// At quit, keeps notes nobody exported in the state folder.
    pub(super) fn notes_recover(&self) {
        let mut files: Vec<_> = self
            .notes
            .by_file
            .iter()
            .filter(|(f, n)| !n.is_empty() && !self.notes.exported.contains(*f))
            .collect();
        if files.is_empty() || self.private {
            return;
        }
        files.sort_by(|a, b| a.0.cmp(b.0));
        let mut text = String::from("# Fio review notes (not exported)\n");
        for (file, notes) in files {
            let body = export_notes("", notes);
            let body = body.split_once('\n').map_or("", |(_, rest)| rest);
            text.push_str(&format!("\n## {}\n{body}", file.display()));
        }
        let _ = super::model::save_notes_recovery(self.private, &text);
    }

    pub(super) fn notes_export(&mut self, dest: &std::path::Path) -> Result<(), String> {
        let notes = self.notes_here();
        if notes.is_empty() {
            return Err("Add a note before exporting.".into());
        }
        let dest = if dest.extension().is_none() {
            // The dialog asked only about the name as typed.
            super::model::save_name(dest, "md")?
        } else {
            dest.to_path_buf()
        };
        let title = self
            .file_path()
            .map(super::model::file_title)
            .unwrap_or_default();
        std::fs::write(&dest, export_notes(&title, notes))
            .map_err(|_| "Could not save the notes.")?;
        if let Some(file) = self.file_path().map(PathBuf::from) {
            self.notes.exported.insert(file);
        }
        self.note_controls();
        self.toast("Notes exported.");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_keep_the_original_frame_and_file() {
        let mut notes = Notes::default();
        let a = PathBuf::from("/a.mkv");
        let b = PathBuf::from("/b.mkv");
        notes.begin(a.clone(), 10.);
        notes.begin(b.clone(), 2.);
        assert_eq!(notes.submit(b.clone(), 6., "second"), Ok(0));
        notes.begin(a.clone(), 40.);
        assert_eq!(notes.submit(a.clone(), 45., "first"), Ok(0));
        assert_eq!(notes.by_file[&a][0].at, 10.);
        assert_eq!(notes.by_file[&b][0].at, 2.);
        assert_eq!(notes.by_file[&a][0].text, "first");
        assert_eq!(notes.by_file[&b][0].text, "second");
        assert!(notes.drafts.is_empty());
    }
    #[test]
    fn an_empty_draft_does_not_date_a_later_note() {
        let mut notes = Notes::default();
        let f = PathBuf::from("/a.mkv");
        notes.begin(f.clone(), 10.);
        notes.drop_empty(&f);
        notes.begin(f.clone(), 60.);
        notes.drafts.get_mut(&f).unwrap().text = "x".into();
        notes.drop_empty(&f);
        assert_eq!(notes.submit(f.clone(), 90., "x"), Ok(0));
        assert_eq!(notes.by_file[&f][0].at, 60.);
    }
    #[test]
    fn keeps_time_order_and_refuses_blanks_and_repeats() {
        let mut notes = Notes::default();
        let f = PathBuf::from("/a.mkv");
        assert_eq!(notes.submit(f.clone(), 10.0004, "late"), Ok(0));
        assert_eq!(notes.submit(f.clone(), 2., " early "), Ok(0));
        notes.exported.insert(f.clone());
        assert!(notes.submit(f.clone(), 2., "early").is_err());
        assert!(notes.submit(f.clone(), 3., "   ").is_err());
        assert!(notes.submit(f.clone(), f64::NAN, "x").is_err());
        assert!(notes.exported.contains(&f));
        let got: Vec<_> = notes.by_file[&f]
            .iter()
            .map(|n| (n.at, n.text.as_str()))
            .collect();
        assert_eq!(got, [(2., "early"), (10., "late")]);
    }

    #[test]
    fn edits_hold_the_original_time_until_explicitly_retimed() {
        let mut notes = Notes::default();
        let f = PathBuf::from("/film.mkv");
        notes.submit(f.clone(), 2., "one").unwrap();
        notes.submit(f.clone(), 5., "two").unwrap();
        assert_eq!(notes.edit(f.clone(), 0).as_deref(), Some("one"));
        assert!(notes.edit(f.clone(), 1).is_none());
        notes.submit(f.clone(), 12., "new").unwrap();
        assert_eq!(notes.by_file[&f][0].at, 2.);
        notes.exported.insert(f.clone());
        notes.edit(f.clone(), 0).unwrap();
        notes.drafts.get_mut(&f).unwrap().at = 5.;
        assert!(notes.submit(f.clone(), 16., "two").is_err());
        assert_eq!(notes.by_file[&f][0].text, "new");
        assert!(notes.exported.contains(&f));
        notes.drafts.get_mut(&f).unwrap().at = 8.;
        assert_eq!(notes.submit(f.clone(), 17., "moved"), Ok(1));
        assert_eq!(notes.by_file[&f].len(), 2);
        assert_eq!(notes.by_file[&f][1].at, 8.);
        assert!(!notes.exported.contains(&f));
    }
}

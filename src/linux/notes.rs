//! Timecoded review notes, as on Windows: kept in memory per file until the
//! viewer exports them as Markdown.
use super::Desktop;
use crate::review_notes::{Note, export_notes, stamp};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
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
}

impl Notes {
    fn begin(&mut self, file: PathBuf, at: f64) {
        self.drafts.entry(file).or_insert_with(|| Draft {
            at,
            text: String::new(),
        });
    }

    fn submit(&mut self, file: PathBuf, fallback: f64, text: &str) -> Option<f64> {
        let at = self.drafts.get(&file).map_or(fallback, |draft| draft.at);
        if !self.add(file.clone(), at, text) {
            return None;
        }
        self.drafts.remove(&file);
        Some((at * 1000.).round() / 1000.)
    }

    /// Insert in time order; refuse blanks and exact repeats.
    fn add(&mut self, file: PathBuf, at: f64, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() || !at.is_finite() || at < 0. {
            return false;
        }
        let at = (at * 1000.).round() / 1000.;
        self.exported.remove(&file);
        let notes = self.by_file.entry(file).or_default();
        if notes.iter().any(|n| n.at == at && n.text == text) {
            return false;
        }
        let i = notes.partition_point(|n| n.at <= at);
        notes.insert(
            i,
            Note {
                at,
                text: text.to_owned(),
            },
        );
        true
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
    }

    pub(super) fn note_begin(&mut self) {
        if let Some(file) = self.file_path().map(PathBuf::from) {
            if self.ui.entry("note_text").is_empty() {
                self.notes.drafts.remove(&file);
            }
            self.notes.begin(file, self.position);
        }
        self.notes_ui();
        self.ui.pop_note();
    }

    pub(super) fn note_changed(&mut self) {
        let Some(file) = self.file_path().map(PathBuf::from) else {
            return;
        };
        let text = self.ui.entry("note_text");
        if text.is_empty() {
            self.notes.drafts.remove(&file);
        } else {
            self.notes.begin(file.clone(), self.position);
            if let Some(draft) = self.notes.drafts.get_mut(&file) {
                draft.text = text;
            }
        }
        self.note_heading();
    }

    fn note_heading(&self) {
        let draft = self.file_path().and_then(|p| self.notes.drafts.get(p));
        let heading = draft.map_or_else(
            || "Notes at a time in this file".to_owned(),
            |d| format!("Note at {}", stamp(d.at, true)),
        );
        self.ui.label("notes_heading", &heading);
    }

    fn notes_here(&self) -> &[Note] {
        self.file_path()
            .and_then(|p| self.notes.by_file.get(p))
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn notes_ui(&self) {
        self.note_heading();
        let notes = self.notes_here();
        let rows: Vec<String> = if notes.is_empty() {
            vec!["No notes for this file".into()]
        } else {
            notes
                .iter()
                .map(|n| {
                    let text: String = n.text.chars().take(60).collect();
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
        self.ui.enable("add_note", file);
        self.ui.enable("lab_note", file);
        for id in ["notes", "jump_note", "del_note", "export_notes"] {
            self.ui.enable(id, !notes.is_empty());
        }
    }

    pub(super) fn note_add(&mut self) -> Result<(), String> {
        let Some(file) = self.file_path().map(PathBuf::from) else {
            return Err("Notes work on local files.".into());
        };
        let text = self.ui.entry("note_text");
        let Some(at) = self.notes.submit(file, self.position, &text) else {
            return Err("Type a new note first.".into());
        };
        self.ui.clear_entry("note_text");
        let i = self.notes_here().partition_point(|n| n.at <= at);
        self.notes_ui();
        self.ui.choose("notes", i.saturating_sub(1));
        self.toast("Note added. Export to keep it.");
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
        assert_eq!(notes.submit(b.clone(), 6., "second"), Some(2.));
        notes.begin(a.clone(), 40.);
        assert_eq!(notes.submit(a.clone(), 45., "first"), Some(10.));
        assert_eq!(notes.by_file[&a][0].text, "first");
        assert_eq!(notes.by_file[&b][0].text, "second");
        assert!(notes.drafts.is_empty());
    }
    #[test]
    fn keeps_time_order_and_refuses_blanks_and_repeats() {
        let mut notes = Notes::default();
        let f = PathBuf::from("/a.mkv");
        assert!(notes.add(f.clone(), 10.0004, "late"));
        assert!(notes.add(f.clone(), 2., " early "));
        assert!(!notes.add(f.clone(), 2., "early"));
        assert!(!notes.add(f.clone(), 3., "   "));
        assert!(!notes.add(f.clone(), f64::NAN, "x"));
        let got: Vec<_> = notes.by_file[&f]
            .iter()
            .map(|n| (n.at, n.text.as_str()))
            .collect();
        assert_eq!(got, [(2., "early"), (10., "late")]);
    }
}

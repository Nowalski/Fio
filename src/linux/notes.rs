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
    /// Files whose notes are unchanged since their last export.
    exported: HashSet<PathBuf>,
}

impl Notes {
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
    fn notes_here(&self) -> &[Note] {
        self.file_path()
            .and_then(|p| self.notes.by_file.get(p))
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn notes_ui(&self) {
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
        if !self.notes.add(file, self.position, &text) {
            return Err("Type a new note first.".into());
        }
        self.ui.clear_entry("note_text");
        let at = (self.position * 1000.).round() / 1000.;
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

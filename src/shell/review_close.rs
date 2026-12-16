//! Deliberate exit flow for submitted notes and drafts. Nothing is lost on a
//! dismiss, on changing files, or on an unsuccessful save.
use super::*;

impl App {
    fn active_draft(&self) -> (Option<&Path>, String) {
        (self.queue.playing(), text(self.ctrl(ENTRY)))
    }

    pub(super) fn review_counts(&self) -> (usize, usize) {
        let (active, text) = self.active_draft();
        self.journal.pending_counts(&self.unsaved, active, &text)
    }

    pub(super) fn request_close(&mut self) {
        if self.closing {
            return;
        }
        if self.review_counts() == (0, 0) {
            self.close();
        } else {
            if self.drawer != Drawer::ReviewExit {
                self.return_from_review_exit = Some(self.drawer);
                self.review_exit_error = None;
            }
            self.open_tool(Drawer::ReviewExit);
        }
    }

    pub(super) fn exit_review_choice(&mut self, action: usize) {
        if self.drawer != Drawer::ReviewExit {
            return;
        }
        match action {
            REVIEW_KEEP => self.close_tool(true),
            REVIEW_DISCARD => {
                self.return_from_review_exit = None;
                self.close();
            }
            REVIEW_SAVE => {
                let (active, draft) = self.active_draft();
                let recovery = self.journal.recovery_packet(active, &draft);
                let result = serde_json::to_vec_pretty(&recovery)
                    .map_err(std::io::Error::other)
                    .and_then(|data| workspace::save("Session notes", "json", &data));
                match result {
                    Ok(_) => {
                        self.return_from_review_exit = None;
                        self.close();
                    }
                    Err(_) => {
                        // Keep the window, the original unsaved set, and every
                        // draft. Choosing a different action remains explicit.
                        self.review_exit_error = Some("Couldn't save. Your notes are still open.");
                        self.repaint_tool();
                        unsafe {
                            SetFocus(self.ctrl(REVIEW_KEEP));
                        }
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}

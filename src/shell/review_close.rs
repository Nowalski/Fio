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

    /// Windows is ending the session: keep unsaved notes and drafts in a
    /// recovery file (the exit prompt's "Save"), unless browsing privately.
    pub(super) fn save_review_for_session_end(&mut self) {
        if self.private || self.review_counts() == (0, 0) {
            return;
        }
        let (active, draft) = self.active_draft();
        let recovery = self.journal.recovery_packet(active, &draft);
        if let Ok(data) = serde_json::to_vec_pretty(&recovery) {
            let _ = workspace::save("Session notes", "json", &data);
        }
    }

    pub(super) fn request_close(&mut self) {
        if self.closing {
            return;
        }
        // Closed from the taskbar while minimized: bring the window back, or
        // the question would stay out of sight. Posted, since a restore sends
        // messages that need the app.
        let hidden = unsafe { IsIconic(self.hwnd) != 0 };
        let hwnd = self.hwnd;
        let restore = || unsafe {
            PostMessageW(hwnd, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
        };
        if !self.scene_can_replace_draft() {
            if hidden {
                restore();
            }
            return;
        }
        if hidden && self.review_counts() != (0, 0) {
            restore();
            unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) };
            return;
        }
        // An explicit close supersedes any still-pending comparison.
        if self.lab_drop.reviewing() {
            self.lab_drop.cancel_review();
            self.layout_tool();
        }
        if self.review_counts() == (0, 0) {
            self.complete_requested_exit();
        } else {
            if self.drawer != Drawer::ReviewExit {
                self.return_from_review_exit = Some(self.drawer);
                self.review_exit_error = None;
            }
            self.open_tool(Drawer::ReviewExit);
        }
    }

    pub(super) fn request_install(&mut self) {
        if self.private
            || self.closing
            || self.update_task.is_some()
            || !self
                .update_ready
                .as_ref()
                .is_some_and(|i| i.channel() == self.settings.update_channel)
        {
            return;
        }
        if !self.scene_can_replace_draft() {
            return;
        }
        self.pending_update_install = true;
        self.request_close();
    }

    fn complete_requested_exit(&mut self) {
        if !std::mem::take(&mut self.pending_update_install) {
            self.close();
            return;
        }
        self.remember();
        if self.ready {
            self.settings.volume = self.state.volume.clamp(0., 100.);
        }
        let result = if self.settings.write().is_err() {
            Err("Couldn't save preferences. Fio is still open.")
        } else if let Some(installer) = &mut self.update_ready {
            installer.launch()
        } else {
            Err("The verified installer is missing. Check for updates again.")
        };
        match result {
            Ok(()) => self.close(),
            Err(problem) => {
                self.update_message = problem.into();
                self.open_tool(Drawer::Updates);
                self.layout_tool();
            }
        }
    }

    pub(super) fn exit_review_choice(&mut self, action: usize) {
        if self.drawer != Drawer::ReviewExit {
            return;
        }
        match action {
            REVIEW_KEEP => self.close_tool(true),
            REVIEW_DISCARD => {
                if self.resume_lab_drop() {
                    return;
                }
                self.return_from_review_exit = None;
                self.complete_requested_exit();
            }
            REVIEW_SAVE => {
                let (active, draft) = self.active_draft();
                let recovery = self.journal.recovery_packet(active, &draft);
                let result = serde_json::to_vec_pretty(&recovery)
                    .map_err(std::io::Error::other)
                    .and_then(|data| workspace::save("Session notes", "json", &data));
                match result {
                    Ok(_) => {
                        if self.resume_lab_drop() {
                            return;
                        }
                        self.return_from_review_exit = None;
                        self.complete_requested_exit();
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

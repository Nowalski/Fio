//! Keeps a Mac's display awake while a video plays. mpv draws into Fio's
//! own window here, so its `stop-screensaver` has no window to act on.
//! `caffeinate` ships with macOS; `-w` ends it with Fio, even after a crash.
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Awake {
    held: Option<Child>,
    /// The last failed start; tried again a minute later.
    failed: Option<Instant>,
}

impl Awake {
    /// Holds the display on while `want`, and lets it go otherwise.
    pub fn set(&mut self, want: bool) {
        if let Some(child) = self.held.as_mut()
            && child.try_wait().ok().flatten().is_some()
        {
            self.held = None;
        }
        let resting = self
            .failed
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        if want == self.held.is_some() || (want && resting) {
            return;
        }
        if want {
            match Command::new("/usr/bin/caffeinate")
                .args(["-d", "-i", "-w", &std::process::id().to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(child) => {
                    self.held = Some(child);
                    self.failed = None;
                }
                Err(_) => self.failed = Some(Instant::now()),
            }
        } else if let Some(mut child) = self.held.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false);
    }
}

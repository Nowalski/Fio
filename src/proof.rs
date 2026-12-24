//! Opt-in, development-only local acceptance checks. No network or personal footage.
use crate::core::title;
use crate::engine::{Command, Engine, Info, Notice, State};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Harness {
    engine: Engine,
    state: State,
    info: Info,
    path: PathBuf,
    gpu: bool,
    adapter: String,
    closed: bool,
}
impl Harness {
    fn wait(&mut self, expected: &str) -> Result<(), String> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            let Ok(ev) = self.engine.rx.try_recv() else {
                thread::sleep(Duration::from_millis(2));
                continue;
            };
            let kind = match ev {
                Notice::Ready(s) => {
                    self.adapter = s;
                    "ready"
                }
                Notice::Problem(s) | Notice::OpenFailed(_, s) => return Err(s),
                Notice::Closed => {
                    self.closed = true;
                    "closed"
                }
                Notice::State(s) => {
                    self.state = s;
                    "state"
                }
                Notice::Info(s) => {
                    self.info = *s;
                    "info"
                }
                Notice::Restart(s) => {
                    self.state = s;
                    "restart"
                }
                Notice::Shot(_) => "shot",
                Notice::Frame(_) => "frame",
                Notice::AudioDevices(..) => "devices",
                Notice::PictureRejected(e) => return Err(e.into()),
                Notice::Loaded(..) => "loaded",
                Notice::LiveDecode(..)
                | Notice::DecodeMode(..)
                | Notice::AudioReconnected(..)
                | Notice::SubtitleLine(_)
                | Notice::SubtitleStepped(..)
                | Notice::Letterbox(..) => {
                    continue;
                }
            };
            if kind == expected {
                return Ok(());
            }
            if self.closed {
                return Err("Engine shut down".into());
            }
        }
        Err(format!(
            "No {expected} event after 12 seconds; last time {}, pause {}",
            self.state.position, self.state.paused
        ))
    }
    fn shot(&mut self, name: &str) -> Result<Value, String> {
        let file = format!("{name}.{}", if self.gpu { "bmp" } else { "png" });
        self.engine
            .send(Command::Shot(self.path.join(&file), self.gpu, false));
        self.wait("shot")?;
        Ok(json!({"file":file,"state":self.state}))
    }
    fn check(&mut self, root: &std::path::Path) -> Result<Vec<Value>, String> {
        self.wait("ready")?;
        let mut checks = vec![];
        for clip in ["cfr-b.mp4", "vfr-b.mp4", "test-av.mkv", "hdr-signal.mkv"] {
            let media = root.join(clip);
            if !media.is_file() {
                return Err(format!(
                    "Generate {clip} with bench/fixtures.py --full first"
                ));
            }
            let start = Instant::now();
            self.engine.send(Command::Open(
                0,
                crate::media::Source::File(media.clone()),
                true,
                None,
            ));
            self.wait("loaded")?;
            self.wait("restart")?;
            let media_ms = start.elapsed().as_secs_f64() * 1000.;
            let mut shots = vec![];
            if clip.ends_with(".mp4") {
                let prefix = clip.trim_end_matches(".mp4");
                shots.push(self.shot(&format!("{prefix}-begin"))?);
                for ms in [119u32, 120, 121, 280] {
                    self.engine.send(Command::Seek(ms as f64 / 1000.));
                    self.wait("restart")?;
                    shots.push(self.shot(&format!("{prefix}-s{ms}"))?);
                }
                for j in 1..=3 {
                    self.engine.run(&["frame-back-step"]);
                    self.wait("restart")?;
                    shots.push(self.shot(&format!("{prefix}-back{j}"))?);
                }
                let before = self.state.position;
                self.engine.send(Command::ProofStep);
                for _ in 0..32 {
                    self.wait("state")?;
                    if self.state.paused
                        && !self.state.seeking
                        && self.state.position > before + 0.0001
                    {
                        break;
                    }
                }
                if !self.state.paused
                    || self.state.seeking
                    || self.state.position <= before + 0.0001
                {
                    return Err("Forward step did not settle on a later paused frame".into());
                }
                shots.push(self.shot(&format!("{prefix}-forward"))?);
                for ms in [400, 1400, 2200, 5500, 640, 320, 120] {
                    self.engine.send(Command::Seek(ms as f64 / 1000.));
                }
                self.wait("restart")?;
                // Drain further requests until the last settle; the shot must match the last input.
                for _ in 0..5 {
                    thread::sleep(Duration::from_millis(25));
                    while let Ok(n) = self.engine.rx.try_recv() {
                        match n {
                            Notice::Restart(s) | Notice::State(s) => self.state = s,
                            Notice::Problem(e) | Notice::OpenFailed(_, e) => return Err(e),
                            _ => {}
                        }
                    }
                }
                shots.push(self.shot(&format!("{prefix}-burst"))?);
                // A clip shorter than the 200 ms tail margin has no matrix.
                let span = ((self.state.duration * 1000.) as u32)
                    .checked_sub(200)
                    .filter(|&n| n > 0);
                if let Some(span) = span.filter(|_| std::env::args_os().any(|a| a == "--matrix")) {
                    let mut seed = 0xF107_1234u32;
                    for i in 0..100 {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        let ms = seed % span;
                        let start = Instant::now();
                        self.engine.send(Command::Seek(ms as f64 / 1000.));
                        self.wait("restart")?;
                        let delta = start.elapsed().as_secs_f64() * 1000.;
                        let mut row = self.shot(&format!("{prefix}-m{i:03}"))?;
                        row["target_ms"] = json!(ms);
                        row["settled_ms"] = json!(delta);
                        shots.push(row);
                    }
                }
            } else {
                self.engine.send(Command::Seek(1.));
                self.wait("restart")?;
                shots.push(self.shot(clip.trim_end_matches(".mkv"))?);
            }
            checks.push(json!({"clip":title(&media),"request_to_restart_ms":media_ms,"info":self.info,"captures":shots}));
            fs::write(
                self.path.join("progress.json"),
                serde_json::to_vec_pretty(&checks).unwrap(),
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(checks)
    }
}
pub fn run(window: usize, child: usize, gpu: bool, hardware: bool) -> Result<(), String> {
    let here = std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join("artifacts");
    let out = here.join(format!(
        "proof-{}-{}",
        if gpu { "d3d11" } else { "native" },
        if hardware { "auto" } else { "sw" }
    ));
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut h = Harness {
        engine: Engine::start(window, child, (640, 360), gpu, true, hardware, 30.),
        state: State::default(),
        info: Info::default(),
        path: out.clone(),
        gpu,
        adapter: String::new(),
        closed: false,
    };
    let checks = h.check(&here.join("fixtures"));
    h.engine.send(Command::Quit);
    let closed = if !h.closed { h.wait("closed") } else { Ok(()) };
    let report = json!({"renderer":h.adapter,"tests":checks.as_ref().ok(),"error":checks.as_ref().err(),"shutdown_error":closed.as_ref().err()});
    fs::write(
        out.join("results.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    checks?;
    closed
}

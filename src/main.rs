#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() {
    #[cfg(target_os = "macos")]
    macos::prepare();
    if let Err(reason) = linux::run() {
        eprintln!("{reason}");
        std::process::exit(1);
    }
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn main() {
    eprintln!("Fio is not available on this platform yet.");
    std::process::exit(1);
}
#[cfg(windows)]
mod art;
#[cfg(windows)]
mod audio_output;
#[cfg(any(windows, target_os = "linux"))]
mod autosub;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod caption_style;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod chapter_meta;
#[cfg(windows)]
mod chrome;
#[cfg(windows)]
mod core;
#[cfg(windows)]
mod dialog;
#[cfg(any(windows, target_os = "linux"))]
mod dialogue;
#[cfg(windows)]
mod engine;
#[cfg(any(windows, target_os = "linux"))]
mod episode_folder;
mod hold;
#[cfg(any(windows, target_os = "linux"))]
mod intro_match;
#[cfg(any(windows, target_os = "linux"))]
mod intro_pcm;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod letterbox;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod media;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod mpv;
#[cfg(windows)]
mod picture;
#[cfg(any(windows, target_os = "linux"))]
mod playback_stats;
#[cfg(windows)]
mod proof;
#[cfg(any(windows, target_os = "linux"))]
mod release_version;
#[cfg(windows)]
mod render;
#[cfg(any(windows, target_os = "linux"))]
mod review_notes;
#[cfg(any(windows, target_os = "linux"))]
mod scopes;
#[cfg(windows)]
mod seek_index;
#[cfg(windows)]
mod shell;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod sleep_clock;
#[cfg(any(windows, target_os = "linux"))]
mod source_pq;
#[cfg(windows)]
mod startup;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod subtitle_cues;
#[cfg(any(windows, target_os = "linux"))]
mod time_view;
#[cfg(windows)]
mod update;
#[cfg(any(windows, target_os = "linux"))]
mod viewing;
#[cfg(windows)]
mod workspace;
#[cfg(windows)]
use std::{path::PathBuf, ptr::null_mut};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::*;
#[cfg(windows)]
fn main() {
    startup::mark("main");
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let flag = |name: &str| args.iter().take_while(|s| *s != "--").any(|s| s == name);
    if flag("--version") {
        println!("Fio {}", env!("FIO_BUILD_VERSION"));
        return;
    }
    let owned = flag("--d3d11");
    let software = flag("--software");
    if flag("--proof") {
        unsafe {
            let test = windows_sys::core::w!("STATIC");
            let window = CreateWindowExW(
                0,
                test,
                test,
                WS_OVERLAPPEDWINDOW,
                10,
                10,
                700,
                400,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            let child = CreateWindowExW(
                0,
                test,
                test,
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                640,
                360,
                window,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            let result = proof::run(window as usize, child as usize, owned, !software);
            DestroyWindow(window);
            if let Err(e) = result {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // As in other desktop players, "--" terminates flags. A literal media
    // filename starting with "--" can still be opened from a shortcut.
    let mut positional = false;
    let mut files = Vec::new();
    for s in &args {
        if !positional && s == "--" {
            positional = true;
        } else if positional || !s.to_string_lossy().starts_with("--") {
            files.push(PathBuf::from(s));
        }
    }
    let compare = if flag("--compare") && files.len() == 2 {
        files.pop().and_then(|f| std::path::absolute(f).ok())
    } else {
        None
    };
    let launch = shell::Launch {
        owned,
        software,
        private: flag("--private"),
        paused: flag("--pause") || compare.is_some(),
        mute: flag("--mute"),
        files,
        compare,
    };
    let result = shell::run(launch);
    startup::flush();
    if let Err(e) = result {
        unsafe {
            MessageBoxW(
                null_mut(),
                chrome::wide(&e).as_ptr(),
                windows_sys::core::w!("Fio Player"),
                MB_ICONERROR | MB_OK,
            );
        }
        std::process::exit(1);
    }
}

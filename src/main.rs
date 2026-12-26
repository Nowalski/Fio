#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() {
    #[cfg(target_os = "macos")]
    macos::prepare();
    let result = linux::run();
    autosub::settle();
    if let Err(reason) = result {
        eprintln!("{reason}");
        std::process::exit(1);
    }
}
#[cfg(not(any(windows, unix)))]
fn main() {
    eprintln!("Fio is not available on this platform yet.");
    std::process::exit(1);
}
// The Linux and Mac desktops draw only its icons, not the window parts.
#[cfg_attr(not(windows), allow(dead_code))]
mod art;
#[cfg(windows)]
mod audio_output;
#[cfg(any(windows, unix))]
mod autosub;
#[cfg(any(windows, unix))]
mod caption_style;
#[cfg(any(windows, unix))]
mod chapter_meta;
#[cfg(windows)]
mod chrome;
#[cfg(windows)]
mod core;
#[cfg(windows)]
mod dialog;
#[cfg(any(windows, unix))]
mod dialogue;
#[cfg(windows)]
mod engine;
#[cfg(any(windows, unix))]
mod episode_folder;
mod glyphs;
mod hold;
#[cfg(any(windows, unix))]
mod intro_match;
#[cfg(any(windows, unix))]
mod intro_pcm;
#[cfg(any(windows, unix))]
mod languages;
#[cfg(any(windows, unix))]
mod letterbox;
#[cfg(any(windows, unix))]
mod media;
#[cfg(any(windows, unix))]
mod mpv;
#[cfg(windows)]
mod picture;
#[cfg(any(windows, unix))]
mod playback_stats;
#[cfg(windows)]
mod proof;
#[cfg(any(windows, unix))]
mod release_version;
#[cfg(windows)]
mod render;
#[cfg(any(windows, unix))]
mod review_notes;
#[cfg(any(windows, unix))]
mod scopes;
#[cfg(windows)]
mod seek_index;
#[cfg(windows)]
mod shell;
#[cfg(any(windows, unix))]
mod sleep_clock;
#[cfg(any(windows, unix))]
mod source_pq;
#[cfg(windows)]
mod startup;
#[cfg(any(windows, unix))]
mod subtitle_cues;
#[cfg(any(windows, unix))]
mod time_view;
#[cfg(any(windows, unix))]
mod track_memory;
#[cfg(windows)]
mod update;
#[cfg(any(windows, unix))]
mod viewing;
#[cfg(windows)]
mod workspace;
#[cfg(windows)]
use std::{path::PathBuf, ptr::null_mut};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::*;
#[cfg(windows)]
fn main() -> std::process::ExitCode {
    startup::mark("main");
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let flag = |name: &str| args.iter().take_while(|s| *s != "--").any(|s| s == name);
    if flag("--version") {
        println!("Fio {}", env!("FIO_BUILD_VERSION"));
        return std::process::ExitCode::SUCCESS;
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
        return std::process::ExitCode::SUCCESS;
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
    autosub::settle();
    startup::flush();
    result.unwrap_or_else(|e| {
        unsafe {
            MessageBoxW(
                null_mut(),
                chrome::wide(&e).as_ptr(),
                windows_sys::core::w!("Fio Player"),
                MB_ICONERROR | MB_OK,
            );
        }
        std::process::ExitCode::FAILURE
    })
}

//! Keep the DWM-only diagnostic available on Windows without requiring
//! Windows APIs to build or test Fio on other platforms.
#[cfg(windows)]
#[path = "windows/measure_fio.rs"]
mod diagnostic;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    diagnostic::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This developer tool requires Windows.");
    std::process::exit(1);
}

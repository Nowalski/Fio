//! Opt-in, path-free first-picture timing. No file I/O until the player closes.
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

struct Trace {
    path: PathBuf,
    first: Mutex<BTreeMap<&'static str, i64>>,
}

static ACTIVE: OnceLock<Option<Trace>> = OnceLock::new();

pub fn mark(event: &'static str) {
    let Some(trace) = ACTIVE.get_or_init(|| {
        std::env::var_os("FIO_STARTUP_TRACE").map(|path| Trace {
            path: path.into(),
            first: Mutex::new(BTreeMap::new()),
        })
    }) else {
        return;
    };
    let mut qpc = 0;
    if unsafe { QueryPerformanceCounter(&mut qpc) } != 0
        && let Ok(mut first) = trace.first.lock()
    {
        first.entry(event).or_insert(qpc);
    }
}

pub fn flush() {
    let Some(Some(trace)) = ACTIVE.get() else {
        return;
    };
    let mut frequency = 0;
    if unsafe { QueryPerformanceFrequency(&mut frequency) } == 0 {
        return;
    }
    if let Ok(first) = trace.first.lock()
        && let Ok(mut output) = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&trace.path)
    {
        let _ = serde_json::to_writer(
            &mut output,
            &serde_json::json!({
                "qpc_frequency": frequency,
                "marks": &*first,
            }),
        );
        let _ = output.write_all(b"\n");
    }
}

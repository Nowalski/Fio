//! Keeps the screen on while a video plays. mpv draws into Fio's own
//! window here, so its `stop-screensaver` has no window to act on.
//!
//! Asks the desktop over D-Bus: `org.freedesktop.ScreenSaver` (KDE, Xfce,
//! Cinnamon, MATE and others), then GNOME's session manager.
use super::ffi::*;
use std::ptr::null_mut;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(60);
const REASON: &std::ffi::CStr = c"Playing video";

/// Asks from a thread of its own: a desktop service that hangs would
/// otherwise stop the picture and the controls until the call times out.
#[derive(Default)]
pub struct Awake {
    asked: Option<bool>,
    ask: Option<Sender<bool>>,
    done: Option<Receiver<()>>,
}

impl Awake {
    /// Holds the screen on while `want`, and lets it go otherwise.
    pub fn set(&mut self, want: bool) {
        if self.asked == Some(want) || (self.asked.is_none() && !want) {
            return;
        }
        if self.ask.is_none() {
            let (ask, asks) = channel();
            let (end, done) = channel();
            let started = std::thread::Builder::new()
                .name("fio-awake".into())
                .spawn(move || {
                    keep(&asks);
                    let _ = end.send(());
                });
            if started.is_err() {
                return;
            }
            self.ask = Some(ask);
            self.done = Some(done);
        }
        if let Some(ask) = &self.ask {
            let _ = ask.send(want);
        }
        self.asked = Some(want);
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // Ends the thread, which lets the screen go. If the service hangs,
        // the desktop does that itself once Fio's connection closes.
        self.ask = None;
        if let Some(done) = self.done.take() {
            let _ = done.recv_timeout(Duration::from_millis(300));
        }
    }
}

/// Follows what is asked until the player goes away.
fn keep(asks: &Receiver<bool>) {
    let mut hold = Hold::default();
    let mut want = false;
    loop {
        match asks.recv_timeout(if want { RETRY } else { Duration::MAX }) {
            Ok(v) => want = v,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Only the newest of several quick changes matters.
        while let Ok(v) = asks.try_recv() {
            want = v;
        }
        hold.set(want);
    }
    hold.set(false);
}

#[derive(Default)]
struct Hold {
    /// Which service holds the screen on, and its cookie.
    held: Option<(Service, u32)>,
    /// The last failed attempt; asked again a minute later (the service
    /// may not be up yet at login, or a call timed out).
    failed: Option<Instant>,
}

#[derive(Clone, Copy)]
enum Service {
    ScreenSaver,
    Gnome,
}

impl Hold {
    /// Only talks to the desktop when what is wanted changes.
    fn set(&mut self, want: bool) {
        let resting = self.failed.is_some_and(|t| t.elapsed() < RETRY);
        if want == self.held.is_some() || (want && resting) {
            return;
        }
        let Some(bus) = session_bus() else {
            self.failed = Some(Instant::now());
            self.held = None;
            return;
        };
        unsafe {
            if want {
                self.held = inhibit(bus);
                self.failed = self.held.is_none().then(Instant::now);
            } else if let Some((service, cookie)) = self.held.take() {
                let (name, path, iface, method) = match service {
                    Service::ScreenSaver => (
                        c"org.freedesktop.ScreenSaver",
                        c"/org/freedesktop/ScreenSaver",
                        c"org.freedesktop.ScreenSaver",
                        c"UnInhibit",
                    ),
                    Service::Gnome => (
                        c"org.gnome.SessionManager",
                        c"/org/gnome/SessionManager",
                        c"org.gnome.SessionManager",
                        c"Uninhibit",
                    ),
                };
                let args = g_variant_new(c"(u)".as_ptr(), cookie);
                call(bus, name, path, iface, method, args);
            }
            g_object_unref(bus);
        }
    }
}

fn session_bus() -> Option<Ptr> {
    let mut err = null_mut();
    // G_BUS_TYPE_SESSION
    let bus = unsafe { g_bus_get_sync(2, null_mut(), &mut err) };
    if !err.is_null() {
        unsafe { g_error_free(err) };
    }
    (!bus.is_null()).then_some(bus)
}

unsafe fn inhibit(bus: Ptr) -> Option<(Service, u32)> {
    unsafe {
        let args = g_variant_new(c"(ss)".as_ptr(), c"Fio".as_ptr(), REASON.as_ptr());
        if let Some(cookie) = call(
            bus,
            c"org.freedesktop.ScreenSaver",
            c"/org/freedesktop/ScreenSaver",
            c"org.freedesktop.ScreenSaver",
            c"Inhibit",
            args,
        ) {
            return Some((Service::ScreenSaver, cookie));
        }
        // Flag 8: the session is not marked idle.
        let args = g_variant_new(
            c"(susu)".as_ptr(),
            c"Fio".as_ptr(),
            0u32,
            REASON.as_ptr(),
            8u32,
        );
        call(
            bus,
            c"org.gnome.SessionManager",
            c"/org/gnome/SessionManager",
            c"org.gnome.SessionManager",
            c"Inhibit",
            args,
        )
        .map(|cookie| (Service::Gnome, cookie))
    }
}

/// Calls a method (consuming `args`) and returns its `u` reply, if any.
unsafe fn call(
    bus: Ptr,
    name: &std::ffi::CStr,
    path: &std::ffi::CStr,
    iface: &std::ffi::CStr,
    method: &std::ffi::CStr,
    args: Ptr,
) -> Option<u32> {
    unsafe {
        let mut err = null_mut();
        let inhibit = method.to_bytes().starts_with(b"Inhibit");
        // A GVariantType is its type string; GDBus checks the reply for us.
        let reply_type = if inhibit {
            c"(u)".as_ptr()
        } else {
            c"()".as_ptr()
        };
        let reply = g_dbus_connection_call_sync(
            bus,
            name.as_ptr(),
            path.as_ptr(),
            iface.as_ptr(),
            method.as_ptr(),
            args,
            reply_type as Ptr,
            0,
            1500,
            null_mut(),
            &mut err,
        );
        if !err.is_null() {
            g_error_free(err);
        }
        if reply.is_null() {
            return None;
        }
        let mut cookie = 0u32;
        if inhibit {
            g_variant_get(reply, c"(u)".as_ptr(), &mut cookie);
        }
        g_variant_unref(reply);
        Some(cookie)
    }
}

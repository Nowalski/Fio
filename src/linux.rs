//! First Linux desktop lane: a resizable X11/XWayland window with the same
//! local admission and libmpv client API as Windows. No distro-global changes.
use crate::{
    media,
    mpv::{Api, Player},
};
use std::{
    ffi::{CString, c_char, c_int, c_long, c_uint, c_ulong, c_void},
    path::{Path, PathBuf},
    ptr::null,
    thread,
    time::{Duration, Instant},
};
type Display = c_void;
type Xid = c_ulong;
const TOP: i32 = 36;
const BOTTOM: i32 = 30;

#[repr(C)]
#[derive(Clone, Copy)]
struct Key {
    kind: c_int,
    serial: Xid,
    send: c_int,
    display: *mut Display,
    window: Xid,
    root: Xid,
    subwindow: Xid,
    time: Xid,
    x: c_int,
    y: c_int,
    rx: c_int,
    ry: c_int,
    state: c_uint,
    code: c_uint,
    screen: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Resize {
    kind: c_int,
    serial: Xid,
    send: c_int,
    display: *mut Display,
    event: Xid,
    window: Xid,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    border: c_int,
    above: Xid,
    override_redirect: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Client {
    kind: c_int,
    serial: Xid,
    send: c_int,
    display: *mut Display,
    window: Xid,
    message: Xid,
    format: c_int,
    data: [c_long; 5],
}
#[repr(C)]
union Event {
    kind: c_int,
    key: Key,
    resize: Resize,
    client: Client,
    pad: [c_long; 24],
}
#[link(name = "X11")]
unsafe extern "C" {
    fn XOpenDisplay(name: *const c_char) -> *mut Display;
    fn XDefaultRootWindow(display: *mut Display) -> Xid;
    fn XCloseDisplay(display: *mut Display) -> c_int;
    fn XCreateSimpleWindow(
        display: *mut Display,
        parent: Xid,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        border: c_uint,
        edge: Xid,
        bg: Xid,
    ) -> Xid;
    fn XStoreName(display: *mut Display, win: Xid, name: *const c_char) -> c_int;
    fn XInternAtom(display: *mut Display, name: *const c_char, only_if_exists: c_int) -> Xid;
    fn XSetWMProtocols(display: *mut Display, win: Xid, atom: *mut Xid, count: c_int) -> c_int;
    fn XSelectInput(display: *mut Display, win: Xid, events: c_long) -> c_int;
    fn XMapWindow(display: *mut Display, win: Xid) -> c_int;
    fn XDestroyWindow(display: *mut Display, win: Xid) -> c_int;
    fn XResizeWindow(display: *mut Display, win: Xid, width: c_uint, height: c_uint) -> c_int;
    fn XSync(display: *mut Display, discard: c_int) -> c_int;
    fn XPending(display: *mut Display) -> c_int;
    fn XNextEvent(display: *mut Display, event: *mut Event) -> c_int;
    fn XLookupKeysym(key: *mut Key, index: c_int) -> Xid;
    fn XDefaultGC(display: *mut Display, screen: c_int) -> *mut c_void;
    fn XDefaultScreen(display: *mut Display) -> c_int;
    fn XSetForeground(display: *mut Display, gc: *mut c_void, foreground: Xid) -> c_int;
    fn XDrawString(
        display: *mut Display,
        win: Xid,
        gc: *mut c_void,
        x: c_int,
        y: c_int,
        chars: *const c_char,
        len: c_int,
    ) -> c_int;
    fn XGetImage(
        display: *mut Display,
        win: Xid,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        planes: Xid,
        format: c_int,
    ) -> *mut c_void;
    fn XGetPixel(image: *mut c_void, x: c_int, y: c_int) -> Xid;
    fn XDestroyImage(image: *mut c_void) -> c_int;
}

struct Window {
    display: *mut Display,
    parent: Xid,
    video: Xid,
    close: Xid,
    height: i32,
}
impl Window {
    fn new(name: &str) -> Result<Self, String> {
        let title = CString::new(name).map_err(|_| "Invalid window title")?;
        // SAFETY: all Xlib handles stay on this thread, with the display
        // outliving children and GC use. libmpv owns a separate X connection.
        unsafe {
            let display = XOpenDisplay(null());
            if display.is_null() {
                return Err("Fio Linux preview needs an X11 or XWayland display.".into());
            }
            let root = XDefaultRootWindow(display);
            let parent = XCreateSimpleWindow(display, root, 30, 30, 960, 606, 0, 0, 0x121a25);
            let video = XCreateSimpleWindow(display, parent, 0, TOP, 960, 540, 0, 0, 0x06080c);
            let mut close = XInternAtom(display, c"WM_DELETE_WINDOW".as_ptr(), 0);
            XStoreName(display, parent, title.as_ptr());
            XSetWMProtocols(display, parent, &mut close, 1);
            XSelectInput(display, parent, 1 | (1 << 15) | (1 << 17));
            XMapWindow(display, video);
            XMapWindow(display, parent);
            XSync(display, 0);
            Ok(Self {
                display,
                parent,
                video,
                close,
                height: 606,
            })
        }
    }
    fn labels(&self) {
        unsafe {
            let gc = XDefaultGC(self.display, XDefaultScreen(self.display));
            XSetForeground(self.display, gc, 0x83eed5);
            let top = b"FIO   /   LINUX X11 PREVIEW";
            let foot = b"Space Play/Pause   Left/Right Seek   ,/. Frame step   Esc Close";
            XDrawString(
                self.display,
                self.parent,
                gc,
                14,
                24,
                top.as_ptr().cast(),
                top.len() as c_int,
            );
            XDrawString(
                self.display,
                self.parent,
                gc,
                14,
                self.height - 10,
                foot.as_ptr().cast(),
                foot.len() as c_int,
            );
        }
    }
    fn displayed_marker(&self) -> Option<u32> {
        // Fixture geometry: 640x360 marker picture fills the fixed 960x540
        // child in the synthetic --probe run. Sample actual X11 pixels.
        unsafe {
            XSync(self.display, 0);
            let image = XGetImage(self.display, self.video, 0, 0, 960, 540, Xid::MAX, 2);
            if image.is_null() {
                return None;
            }
            let mut id = 0;
            for i in 0..10 {
                let px = XGetPixel(image, (68 + i * 55) * 3 / 2, 327 * 3 / 2);
                if px & 0xff >= 128 {
                    id |= 1 << i;
                }
            }
            XDestroyImage(image);
            Some(id)
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            XDestroyWindow(self.display, self.parent);
            XCloseDisplay(self.display);
        }
    }
}

fn wait(player: &Player, what: &str, good: impl Fn() -> bool) -> Result<(), String> {
    let by = Instant::now() + Duration::from_secs(7);
    while Instant::now() < by {
        if good() {
            return Ok(());
        }
        let event = unsafe { &*(player.api.mpv_wait_event)(player.raw, 0.025) };
        if event.id == 1 {
            break;
        }
    }
    Err(format!("Linux preview did not reach {what}."))
}
fn probe(window: &Window, player: &Player) -> Result<(), String> {
    wait(player, "initial video", || {
        player.number("duration").unwrap_or_default() > 5.
    })?;
    player.command(&["seek", "3.040", "absolute+exact"])?;
    wait(player, "frame 76", || {
        (player.number("time-pos").unwrap_or_default() - 3.040).abs() < 0.0001
            && window.displayed_marker() == Some(76)
    })?;
    player.command(&["frame-step"])?;
    wait(player, "frame 77", || {
        (player.number("time-pos").unwrap_or_default() - 3.080).abs() < 0.0001
            && window.displayed_marker() == Some(77)
    })?;
    println!(
        r#"{{"platform":"linux-x11","decoded_and_presented":[76,77],"seconds":[3.04,3.08],"mpv":"{}","vo":"{}"}}"#,
        player.get("mpv-version"),
        player.get("current-vo")
    );
    Ok(())
}
pub fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let first = args
        .next()
        .ok_or("Usage: FioPlayer [--probe] FILE (local media only)")?;
    let test = first == "--probe";
    let file = if test {
        args.next().ok_or("--probe needs the CFR marker fixture")?
    } else {
        first
    };
    let path = media::normalize(Path::new(&PathBuf::from(file)))
        .filter(|v| media::explicit_file(v))
        .ok_or("Choose an existing local media file.")?;
    let mut window = Window::new("Fio Player — Linux X11 Preview")?;
    let player = Player::new(Api::load()?, window.video as usize, false, test, false, 75.)?;
    player.open_at(&path, None, test)?;
    window.labels();
    if test {
        return probe(&window, &player);
    }
    loop {
        unsafe {
            while XPending(window.display) > 0 {
                let mut event = Event { pad: [0; 24] };
                XNextEvent(window.display, &mut event);
                match event.kind {
                    2 => match XLookupKeysym(&mut event.key, 0) {
                        0xff1b | 0x71 => return Ok(()),
                        0x20 => player.command(&["cycle", "pause"])?,
                        0xff51 => player.command(&["seek", "-5", "relative+exact"])?,
                        0xff53 => player.command(&["seek", "5", "relative+exact"])?,
                        0x2c => player.command(&["frame-back-step"])?,
                        0x2e => player.command(&["frame-step"])?,
                        _ => {}
                    },
                    12 => window.labels(),
                    17 => return Ok(()),
                    22 => {
                        let event = event.resize;
                        if event.window == window.parent
                            && event.width > 0
                            && event.height > TOP + BOTTOM
                        {
                            window.height = event.height;
                            XResizeWindow(
                                window.display,
                                window.video,
                                event.width as u32,
                                (event.height - TOP - BOTTOM) as u32,
                            );
                            window.labels();
                        }
                    }
                    33 if event.client.data[0] as Xid == window.close => return Ok(()),
                    _ => {}
                }
            }
            let e = &*(player.api.mpv_wait_event)(player.raw, 0.);
            if e.id == 1 {
                return Ok(());
            }
            if e.id == 7
                && !e.data.is_null()
                && (*(e.data.cast::<crate::mpv::EndFile>())).reason == 4
            {
                return Err("Fio could not play this file on Linux.".into());
            }
        }
        thread::sleep(Duration::from_millis(15));
    }
}

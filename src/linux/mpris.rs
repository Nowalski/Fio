//! MPRIS: desktop media widgets, media keys and Bluetooth headsets reach
//! Fio while it is in the background, like Windows' media flyout.
//!
//! GDBus calls these handlers on the GTK thread. Commands are queued as UI
//! actions; properties are answered from a snapshot the player refreshes
//! on each tick.
use super::ffi::*;
use super::ui::{Action, emit_action};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString};
use std::ptr::null_mut;

const PATH: &CStr = c"/org/mpris/MediaPlayer2";
const ROOT: &CStr = c"org.mpris.MediaPlayer2";
const PLAYER: &CStr = c"org.mpris.MediaPlayer2.Player";
const XML: &CStr = c"<node>
<interface name='org.mpris.MediaPlayer2'>
 <method name='Raise'/><method name='Quit'/>
 <property name='CanQuit' type='b' access='read'/>
 <property name='CanRaise' type='b' access='read'/>
 <property name='HasTrackList' type='b' access='read'/>
 <property name='Identity' type='s' access='read'/>
 <property name='DesktopEntry' type='s' access='read'/>
 <property name='SupportedUriSchemes' type='as' access='read'/>
 <property name='SupportedMimeTypes' type='as' access='read'/>
</interface>
<interface name='org.mpris.MediaPlayer2.Player'>
 <method name='Next'/><method name='Previous'/><method name='Pause'/>
 <method name='PlayPause'/><method name='Stop'/><method name='Play'/>
 <method name='Seek'><arg direction='in' name='Offset' type='x'/></method>
 <method name='SetPosition'><arg direction='in' name='TrackId' type='o'/><arg direction='in' name='Position' type='x'/></method>
 <method name='OpenUri'><arg direction='in' name='Uri' type='s'/></method>
 <signal name='Seeked'><arg name='Position' type='x'/></signal>
 <property name='PlaybackStatus' type='s' access='read'/>
 <property name='LoopStatus' type='s' access='readwrite'/>
 <property name='Rate' type='d' access='readwrite'/>
 <property name='Shuffle' type='b' access='read'/>
 <property name='Metadata' type='a{sv}' access='read'/>
 <property name='Volume' type='d' access='readwrite'/>
 <property name='Position' type='x' access='read'/>
 <property name='MinimumRate' type='d' access='read'/>
 <property name='MaximumRate' type='d' access='read'/>
 <property name='CanGoNext' type='b' access='read'/>
 <property name='CanGoPrevious' type='b' access='read'/>
 <property name='CanPlay' type='b' access='read'/>
 <property name='CanPause' type='b' access='read'/>
 <property name='CanSeek' type='b' access='read'/>
 <property name='CanControl' type='b' access='read'/>
</interface>
</node>";

/// What the desktop sees; the player fills it in on each tick.
#[derive(Clone, Default, PartialEq)]
pub struct State {
    pub loaded: bool,
    pub playing: bool,
    pub title: String,
    /// Changes with each file, so widgets know the track changed.
    pub track: u64,
    pub length: f64,
    pub position: f64,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    pub volume: f64,
    pub rate: f64,
    pub repeat_file: bool,
    pub repeat_queue: bool,
}

impl State {
    fn status(&self) -> &'static CStr {
        match (self.loaded, self.playing) {
            (false, _) => c"Stopped",
            (true, true) => c"Playing",
            (true, false) => c"Paused",
        }
    }
    fn loop_status(&self) -> &'static CStr {
        if self.repeat_file {
            c"Track"
        } else if self.repeat_queue {
            c"Playlist"
        } else {
            c"None"
        }
    }
    fn track_path(&self) -> CString {
        CString::new(format!("/io/github/nowalski/Fio/track/{}", self.track)).unwrap_or_default()
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static CONNECTION: Cell<Ptr> = const { Cell::new(null_mut()) };
    static NODE: Cell<Ptr> = const { Cell::new(null_mut()) };
    static RETRIED: Cell<bool> = const { Cell::new(false) };
    static OWNED: Cell<bool> = const { Cell::new(false) };
}

static VTABLE: VTable = VTable {
    method_call,
    get_property,
    set_property,
    padding: [null_mut(); 8],
};
// The vtable holds only function pointers and null padding.
unsafe impl Sync for VTable {}

/// Asks for the MPRIS name on the session bus. Does nothing without one.
pub fn start() {
    let mut err = null_mut();
    let node = unsafe { g_dbus_node_info_new_for_xml(XML.as_ptr(), &mut err) };
    if node.is_null() {
        if !err.is_null() {
            unsafe { g_error_free(err) };
        }
        return;
    }
    NODE.set(node);
    own(c"org.mpris.MediaPlayer2.fio");
}

fn own(name: &CStr) {
    // G_BUS_TYPE_SESSION, G_BUS_NAME_OWNER_FLAGS_DO_NOT_QUEUE
    unsafe {
        g_bus_own_name(
            2,
            name.as_ptr(),
            4,
            Some(acquired),
            Some(named),
            Some(lost),
            null_mut(),
            null_mut(),
        );
    }
}

unsafe extern "C" fn named(_: Ptr, _: Str, _: Ptr) {
    OWNED.set(true);
}

/// The bus is up: register the objects once (a retry under another name
/// reuses them).
unsafe extern "C" fn acquired(connection: Ptr, _: Str, _: Ptr) {
    if !CONNECTION.get().is_null() {
        return;
    }
    let node = NODE.get();
    for iface in [ROOT, PLAYER] {
        let info = unsafe { g_dbus_node_info_lookup_interface(node, iface.as_ptr()) };
        let mut err = null_mut();
        let id = unsafe {
            g_dbus_connection_register_object(
                connection,
                PATH.as_ptr(),
                info,
                &VTABLE,
                null_mut(),
                null_mut(),
                &mut err,
            )
        };
        if !err.is_null() {
            unsafe { g_error_free(err) };
        }
        if id == 0 {
            return;
        }
    }
    CONNECTION.set(connection);
}

/// Another Fio already owns the plain name: use a per-process one, as the
/// MPRIS specification suggests.
unsafe extern "C" fn lost(connection: Ptr, _: Str, _: Ptr) {
    if connection.is_null() || OWNED.get() || RETRIED.replace(true) {
        return;
    }
    if let Ok(name) = CString::new(format!(
        "org.mpris.MediaPlayer2.fio.instance{}",
        std::process::id()
    )) {
        own(&name);
    }
}

/// Publishes the player's state and tells the desktop what changed.
pub fn update(next: State) {
    let changed = STATE.with_borrow_mut(|old| {
        if *old == next {
            return None;
        }
        let jumped = old.track == next.track
            && next.loaded
            && (next.position - old.position).abs() > 2.5
            && (next.position - old.position - 0.5).abs() > 2.5;
        let names: Vec<&CStr> = [
            (old.status() != next.status(), c"PlaybackStatus"),
            (
                old.track != next.track || old.title != next.title || old.length != next.length,
                c"Metadata",
            ),
            (old.can_next != next.can_next, c"CanGoNext"),
            (old.can_prev != next.can_prev, c"CanGoPrevious"),
            (
                old.can_seek != next.can_seek || old.loaded != next.loaded,
                c"CanSeek",
            ),
            (old.loaded != next.loaded, c"CanPlay"),
            (old.loaded != next.loaded, c"CanPause"),
            (old.volume != next.volume, c"Volume"),
            (old.rate != next.rate, c"Rate"),
            (old.loop_status() != next.loop_status(), c"LoopStatus"),
        ]
        .into_iter()
        .filter_map(|(c, n)| c.then_some(n))
        .collect();
        *old = next;
        Some((names, jumped))
    });
    let Some((names, jumped)) = changed else {
        return;
    };
    let connection = CONNECTION.get();
    if connection.is_null() {
        return;
    }
    unsafe {
        if !names.is_empty() {
            // Every changing property in one signal; clients just re-read.
            let v = |n: &CStr| property(PLAYER, n);
            let dict = g_variant_new_parsed(
                c"@a{sv} {'PlaybackStatus': %v, 'Metadata': %v, 'CanGoNext': %v, 'CanGoPrevious': %v, 'CanSeek': %v, 'CanPlay': %v, 'CanPause': %v, 'Volume': %v, 'Rate': %v, 'LoopStatus': %v}"
                    .as_ptr(),
                v(c"PlaybackStatus"),
                v(c"Metadata"),
                v(c"CanGoNext"),
                v(c"CanGoPrevious"),
                v(c"CanSeek"),
                v(c"CanPlay"),
                v(c"CanPause"),
                v(c"Volume"),
                v(c"Rate"),
                v(c"LoopStatus"),
            );
            let args =
                g_variant_new_parsed(c"(%s, %@a{sv}, @as [])".as_ptr(), PLAYER.as_ptr(), dict);
            emit_signal(
                connection,
                c"org.freedesktop.DBus.Properties",
                c"PropertiesChanged",
                args,
            );
        }
        if jumped {
            let at = STATE.with_borrow(|s| (s.position * 1e6) as i64);
            let args = g_variant_new_parsed(c"(%x,)".as_ptr(), at);
            emit_signal(connection, PLAYER, c"Seeked", args);
        }
    }
}

unsafe fn emit_signal(connection: Ptr, iface: &CStr, signal: &CStr, args: Ptr) {
    let mut err = null_mut();
    unsafe {
        g_dbus_connection_emit_signal(
            connection,
            null_mut::<i8>() as Str,
            PATH.as_ptr(),
            iface.as_ptr(),
            signal.as_ptr(),
            args,
            &mut err,
        );
        if !err.is_null() {
            g_error_free(err);
        }
    }
}

/// A new (floating) value for a property, or null if there is none.
unsafe fn property(iface: &CStr, name: &CStr) -> Ptr {
    let b = |v: bool| unsafe { g_variant_new_boolean(v as i32) };
    let s = |v: &CStr| unsafe { g_variant_new_string(v.as_ptr()) };
    let none = || unsafe { g_variant_new_parsed(c"@as []".as_ptr()) };
    STATE.with_borrow(|st| unsafe {
        match (iface == ROOT, name.to_bytes()) {
            (true, b"CanQuit") => b(true),
            (true, b"CanRaise") => b(true),
            (true, b"HasTrackList") => b(false),
            (true, b"Identity") => s(c"Fio"),
            (true, b"DesktopEntry") => s(c"io.github.Nowalski.Fio"),
            (true, b"SupportedUriSchemes" | b"SupportedMimeTypes") => none(),
            (false, b"PlaybackStatus") => s(st.status()),
            (false, b"LoopStatus") => s(st.loop_status()),
            (false, b"Rate") => g_variant_new_double(st.rate.max(0.01)),
            (false, b"Shuffle") => b(false),
            (false, b"Metadata") => {
                let title = CString::new(st.title.replace('\0', "")).unwrap_or_default();
                let track = st.track_path();
                if st.loaded {
                    g_variant_new_parsed(
                        c"@a{sv} {'mpris:trackid': <%o>, 'xesam:title': <%s>, 'mpris:length': <%x>}"
                            .as_ptr(),
                        track.as_ptr(),
                        title.as_ptr(),
                        (st.length.max(0.) * 1e6) as i64,
                    )
                } else {
                    g_variant_new_parsed(
                        c"@a{sv} {'mpris:trackid': <objectpath '/org/mpris/MediaPlayer2/TrackList/NoTrack'>}"
                            .as_ptr(),
                    )
                }
            }
            (false, b"Volume") => g_variant_new_double(st.volume / 100.),
            (false, b"Position") => g_variant_new_int64((st.position.max(0.) * 1e6) as i64),
            (false, b"MinimumRate") => g_variant_new_double(crate::hold::SPEEDS[0]),
            (false, b"MaximumRate") => {
                g_variant_new_double(*crate::hold::SPEEDS.last().unwrap_or(&2.))
            }
            (false, b"CanGoNext") => b(st.can_next),
            (false, b"CanGoPrevious") => b(st.can_prev),
            (false, b"CanPlay" | b"CanPause") => b(st.loaded),
            (false, b"CanSeek") => b(st.loaded && st.can_seek),
            (false, b"CanControl") => b(true),
            _ => null_mut(),
        }
    })
}

unsafe extern "C" fn get_property(
    _: Ptr,
    _: Str,
    _: Str,
    iface: Str,
    name: Str,
    _: *mut *mut Error,
    _: Ptr,
) -> Ptr {
    unsafe { property(CStr::from_ptr(iface), CStr::from_ptr(name)) }
}

unsafe extern "C" fn set_property(
    _: Ptr,
    _: Str,
    _: Str,
    _: Str,
    name: Str,
    value: Ptr,
    _: *mut *mut Error,
    _: Ptr,
) -> i32 {
    let st = STATE.with_borrow(Clone::clone);
    unsafe {
        match CStr::from_ptr(name).to_bytes() {
            b"Volume" => emit_action(Action::Slide(
                "volume",
                (g_variant_get_double(value) * 100.).clamp(0., 150.),
            )),
            b"Rate" => {
                let want = g_variant_get_double(value);
                if want > 0. {
                    let i = crate::hold::nearest(want);
                    emit_action(Action::Select("speed", i));
                }
            }
            b"LoopStatus" => {
                let want = CStr::from_ptr(g_variant_get_string(value, null_mut())).to_bytes();
                let (file, queue) = match want {
                    b"Track" => (true, st.repeat_queue),
                    b"Playlist" => (false, true),
                    _ => (false, false),
                };
                if file != st.repeat_file {
                    emit_action(Action::Click("repeat"));
                }
                if queue != st.repeat_queue {
                    emit_action(Action::Click("queue_repeat"));
                }
            }
            _ => {}
        }
    }
    1
}

unsafe extern "C" fn method_call(
    _: Ptr,
    _: Str,
    _: Str,
    _: Str,
    method: Str,
    params: Ptr,
    invocation: Ptr,
    _: Ptr,
) {
    let st = STATE.with_borrow(Clone::clone);
    let toggle = |want_playing: bool| {
        if st.loaded && st.playing != want_playing {
            emit_action(Action::Click("play"));
        }
    };
    unsafe {
        match CStr::from_ptr(method).to_bytes() {
            b"Quit" => emit_action(Action::Close),
            b"Raise" => emit_action(Action::Click("raise")),
            b"Next" => emit_action(Action::Click("next")),
            b"Previous" => emit_action(Action::Click("prev")),
            b"Play" => toggle(true),
            b"Pause" | b"Stop" => toggle(false),
            b"PlayPause" => {
                if st.loaded {
                    emit_action(Action::Click("play"));
                }
            }
            b"Seek" if st.loaded && st.can_seek => {
                let mut offset = 0i64;
                g_variant_get(params, c"(x)".as_ptr(), &mut offset);
                let to = (st.position + offset as f64 / 1e6).clamp(0., st.length.max(0.));
                emit_action(Action::Slide("seek", to));
            }
            b"SetPosition" if st.loaded && st.can_seek => {
                let mut track: Str = null_mut::<i8>() as Str;
                let mut at = 0i64;
                g_variant_get(params, c"(&ox)".as_ptr(), &mut track, &mut at);
                let same = !track.is_null() && CStr::from_ptr(track) == st.track_path().as_c_str();
                let at = at as f64 / 1e6;
                if same && (0. ..=st.length).contains(&at) {
                    emit_action(Action::Slide("seek", at));
                }
            }
            b"OpenUri" => {
                g_dbus_method_invocation_return_dbus_error(
                    invocation,
                    c"org.freedesktop.DBus.Error.NotSupported".as_ptr(),
                    c"Open files from Fio itself.".as_ptr(),
                );
                return;
            }
            _ => {}
        }
        g_dbus_method_invocation_return_value(invocation, null_mut());
    }
}

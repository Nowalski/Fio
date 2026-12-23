//! libmpv API. App-local 2.6+ runtime on Windows, system libmpv 2.x on Unix.
#![cfg_attr(any(target_os = "linux", target_os = "macos"), allow(dead_code))]
#[cfg(any(target_os = "linux", target_os = "macos"))]
use libloading::os::unix::Library;
#[cfg(windows)]
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library,
};
use std::path::Path;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr,
    sync::Arc,
};

pub type Handle = *mut c_void;
#[repr(C)]
pub struct Param {
    pub kind: i32,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct Event {
    pub id: c_int,
    pub error: c_int,
    pub userdata: u64,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct StartFile {
    pub entry: i64,
}
#[repr(C)]
pub struct EndFile {
    pub reason: c_int,
    pub error: c_int,
    pub entry: i64,
}
pub type Callback = Option<unsafe extern "C" fn(*mut c_void)>;

// libmpv's client.h ABI for the formats used by track-list and chapter-list.
// Never interpret a union member without the tag supplied by libmpv.
#[repr(C)]
union NodeValue {
    string: *const c_char,
    flag: c_int,
    integer: i64,
    real: f64,
    list: *const NodeList,
    bytes: *const ByteArray,
}
#[repr(C)]
struct ByteArray {
    ptr: *const u8,
    len: usize,
}
#[repr(C)]
struct NodeList {
    count: c_int,
    values: *const Node,
    keys: *const *const c_char,
}
#[repr(C)]
pub struct Node {
    value: NodeValue,
    format: c_int,
}
impl Node {
    pub fn as_str(&self) -> Option<&str> {
        if self.format != 1 {
            return None;
        }
        let ptr = unsafe { self.value.string };
        (!ptr.is_null())
            .then(|| unsafe { CStr::from_ptr(ptr) }.to_str().ok())
            .flatten()
    }
    fn preview_bytes(&self, expected: usize) -> Option<&[u8]> {
        if self.format != 9 {
            return None;
        }
        let array = unsafe { self.value.bytes.as_ref() }?;
        if array.ptr.is_null() || array.len != expected {
            return None;
        }
        // The command result owns these bytes; walk them before freeing it.
        Some(unsafe { std::slice::from_raw_parts(array.ptr, array.len) })
    }
    pub fn flag(&self) -> bool {
        self.format == 3 && unsafe { self.value.flag != 0 }
    }
    pub fn integer(&self) -> Option<i64> {
        if self.format == 4 {
            Some(unsafe { self.value.integer })
        } else {
            None
        }
    }
    pub fn real(&self) -> Option<f64> {
        (if self.format == 5 {
            Some(unsafe { self.value.real })
        } else {
            self.integer().map(|n| n as f64)
        })
        .filter(|n| n.is_finite())
    }
    fn list(&self, format: c_int) -> Option<(&NodeList, usize)> {
        if self.format != format {
            return None;
        }
        let list = unsafe { self.value.list.as_ref() }?;
        let n = usize::try_from(list.count).ok()?.min(4096);
        (n != 0 && !list.values.is_null()).then_some((list, n))
    }
    pub fn array(&self) -> &[Node] {
        self.list(7)
            .map(|(list, n)| unsafe { std::slice::from_raw_parts(list.values, n) })
            .unwrap_or_default()
    }
    pub fn item(&self, key: &str) -> Option<&Node> {
        let (list, n) = self.list(8)?;
        if list.keys.is_null() {
            return None;
        }
        for i in 0..n {
            // Both memory regions and their strings are owned by the live mpv_node.
            let k = unsafe { *list.keys.add(i) };
            if !k.is_null() && unsafe { CStr::from_ptr(k) }.to_bytes() == key.as_bytes() {
                return Some(unsafe { &*list.values.add(i) });
            }
        }
        None
    }
}
struct OwnedNode<'a>(&'a Api, Node);
impl Drop for OwnedNode<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.mpv_free_node_contents)(&mut self.1) }
    }
}

macro_rules! bindings{
    ($($(#[$m:meta])* $f:ident($($t:ty),*) -> $o:ty;)+) => {
        pub struct Api {
            _dll:Library,
            $($(#[$m])* pub $f:unsafe extern "C" fn($($t),*)->$o,)+
        }
        impl Api {
            pub fn load()->Result<Arc<Self>,String> {
                #[cfg(windows)]
                let path=std::env::current_exe().map_err(|e|e.to_string())?.with_file_name("libmpv-2.dll");
                #[cfg(windows)]
                if !path.is_file(){return Err("libmpv-2.dll is missing. Keep it beside FioPlayer.exe.".into());}
                // SAFETY: explicitly supplied app-local runtime. OS dependencies
                // resolve against System32 or the DLL's directory, never the CWD/PATH.
                unsafe{
                    #[cfg(windows)]
                    let dll=Library::load_with_flags(path,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e|format!("Could not load libmpv: {e}"))?;
                    #[cfg(target_os="linux")]
                    let dll=Library::new("libmpv.so.2").map_err(|e|format!("Install your distro's libmpv2 runtime: {e}"))?;
                    #[cfg(target_os="macos")]
                    let dll=crate::macos::open_mpv()?;
                    $(let $f=*dll.get::<unsafe extern "C" fn($($t),*)->$o>(stringify!($f).as_bytes()).map_err(|e|format!("Missing {}: {e}",stringify!($f)))?;)+
                    let api=Self{_dll:dll,$($f,)+}; let version=(api.mpv_client_api_version)();
                    if version>>16!=2 || (cfg!(windows) && version&65535<6) {
                        return Err(format!("Unsupported libmpv API {version:x}"));
                    }
                    Ok(Arc::new(api))
                }
            }
        }
    }
}
bindings! {
    mpv_client_api_version()->u32;
    mpv_create()->Handle;
    mpv_initialize(Handle)->i32;
    mpv_terminate_destroy(Handle)->();
    mpv_set_option_string(Handle,*const c_char,*const c_char)->i32;
    mpv_command(Handle,*const *const c_char)->i32;
    mpv_command_ret(Handle,*const *const c_char,*mut Node)->i32;
    mpv_command_async(Handle,u64,*const *const c_char)->i32;
    mpv_get_property_string(Handle,*const c_char)->*mut c_char;
    mpv_get_property(Handle,*const c_char,c_int,*mut c_void)->i32;
    mpv_free(*mut c_void)->();
    mpv_free_node_contents(*mut Node)->();
    mpv_wait_event(Handle,f64)->*const Event;
    mpv_set_wakeup_callback(Handle,Callback,*mut c_void)->();
    mpv_observe_property(Handle,u64,*const c_char,i32)->i32;
    mpv_error_string(i32)->*const c_char;
    mpv_render_context_create(*mut Handle,Handle,*mut Param)->i32;
    mpv_render_context_set_update_callback(Handle,Callback,*mut c_void)->();
    mpv_render_context_update(Handle)->u64;
    mpv_render_context_render(Handle,*mut Param)->i32;
    mpv_render_context_report_swap(Handle)->();
    // Linux software-frame scheduling only.
    #[cfg_attr(windows, allow(dead_code))]
    mpv_render_context_get_info(Handle,Param)->i32;
    #[cfg_attr(windows, allow(dead_code))]
    mpv_get_time_us(Handle)->i64;
    mpv_render_context_free(Handle)->();
}

impl Api {
    pub fn check(&self, status: i32) -> Result<(), String> {
        if status >= 0 {
            Ok(())
        } else {
            Err(unsafe { CStr::from_ptr((self.mpv_error_string)(status)) }
                .to_string_lossy()
                .into_owned())
        }
    }
}

pub struct Player {
    pub api: Arc<Api>,
    pub raw: Handle,
}
impl Player {
    pub fn new(
        api: Arc<Api>,
        hwnd: usize,
        render: bool,
        muted: bool,
        hardware: bool,
        vol: f64,
    ) -> Result<Self, String> {
        let raw = unsafe { (api.mpv_create)() };
        #[cfg(windows)]
        crate::startup::mark("mpv_created");
        if raw.is_null() {
            return Err("libmpv initialization failed.".into());
        }
        let this = Self { api, raw };
        for (k, v) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-cursor", "no"),
            ("input-media-keys", "no"),
            ("sub-auto", "exact"),
            // Release folders often keep subtitles in a Subs folder.
            // A path list: `;` separates it on Windows (where folder names
            // ignore case), `:` elsewhere.
            (
                "sub-file-paths",
                if cfg!(windows) {
                    "subs;subtitles;sub"
                } else {
                    "subs:Subs:subtitles:Subtitles:sub:Sub"
                },
            ),
            ("audio-file-auto", "no"),
            ("audio-display", "embedded-first"),
            // next one: each file starts from the preferred languages and
            // its own remembered choice. mpv restores the value each file
            // started with, so a comparison player that set aid=no keeps it.
            ("reset-on-next-file", "aid,sid"),
            ("audio-display", "embedded-first"),
            ("cover-art-auto", "no"),
            ("image-display-duration", "inf"),
            ("keep-open", "yes"),
            ("keep-open-pause", "yes"),
            ("idle", "yes"),
            ("osd-level", "0"),
            ("screenshot-format", "png"),
            ("terminal", "no"),
            ("force-window", "no"),
            ("hwdec", if hardware { "auto-safe" } else { "no" }),
            ("volume-max", "100"),
            ("mute", if muted { "yes" } else { "no" }),
            ("hr-seek", "yes"),
            ("hr-seek-framedrop", "no"),
            ("network-timeout", "3"),
            ("access-references", "no"),
            ("load-unsafe-playlists", "no"),
        ] {
            this.opt(k, v)?;
        }
        this.opt("volume", &vol.to_string())?;
        if render {
            this.opt("vo", "libmpv")?;
        } else {
            this.opt("wid", &hwnd.to_string())?;
            #[cfg(windows)]
            {
                let trace = std::env::var_os("FIO_STARTUP_TRACE").is_some();
                let experimental_vo = trace && std::env::var_os("FIO_LAB_LEGACY_GPU").is_some();
                this.opt(
                    "vo",
                    if experimental_vo {
                        "gpu"
                    } else {
                        "gpu-next,gpu"
                    },
                )?;
                let vulkan_lab = trace && std::env::var_os("FIO_LAB_WIN_VK").is_some();
                this.opt("gpu-context", if vulkan_lab { "winvk" } else { "d3d11" })?;
                this.opt("target-colorspace-hint", "auto")?;
                if trace && std::env::var_os("FIO_LAB_NO_BUILTIN_SCRIPTS").is_some() {
                    for k in [
                        "load-stats-overlay",
                        "load-console",
                        "load-select",
                        "load-positioning",
                        "load-commands",
                        "load-auto-profiles",
                    ] {
                        let _ = this.opt(k, "no");
                    }
                }
                if trace && std::env::var_os("FIO_LAB_FORCE_WINDOW").is_some() {
                    this.opt("force-window", "immediate")?;
                }
                if trace && std::env::var_os("FIO_LAB_COMPOSITION").is_some() {
                    this.opt("d3d11-output-mode", "composition")?;
                }
                if trace && std::env::var_os("FIO_LAB_UNCACHED").is_some() {
                    this.opt("gpu-shader-cache", "no")?;
                } else {
                    native_shader_cache(&this, trace, vulkan_lab);
                }
            }
            #[cfg(target_os = "linux")]
            {
                this.opt(
                    "vo",
                    if std::env::var_os("FIO_LINUX_PROBE_X11").is_some() {
                        "x11"
                    } else {
                        "gpu,x11"
                    },
                )?;
            }
        }
        this.disable_optional_script_options()?;
        #[cfg(windows)]
        crate::startup::mark("mpv_initialize_begin");
        this.api.check(unsafe { (this.api.mpv_initialize)(raw) })?;
        #[cfg(windows)]
        crate::startup::mark("mpv_initialize_end");
        Ok(this)
    }
    /// Independent, audio-free, headless decoder for explicit timeline
    /// previews. Never shares a playback context, output device, or config.
    #[cfg(any(windows, unix))]
    pub fn new_preview(api: Arc<Api>) -> Result<Self, String> {
        Self::new_headless(
            api,
            "lavfi=[scale=256:144:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1]",
        )
    }
    #[cfg(any(windows, unix))]
    pub fn new_pq_probe(api: Arc<Api>) -> Result<Self, String> {
        Self::new_headless(api, crate::source_pq::FILTER)
    }
    #[cfg(any(windows, unix))]
    fn new_headless(api: Arc<Api>, filter: &str) -> Result<Self, String> {
        let raw = unsafe { (api.mpv_create)() };
        if raw.is_null() {
            return Err("Could not start the preview decoder.".into());
        }
        let this = Self { api, raw };
        for (key, value) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("terminal", "no"),
            ("vo", "null"),
            ("audio", "no"),
            ("sub", "no"),
            ("autoload-files", "no"),
            ("access-references", "no"),
            ("load-unsafe-playlists", "no"),
            ("force-window", "no"),
            ("hwdec", "no"),
            ("vd-lavc-threads", "2"),
            ("demuxer-max-bytes", "8MiB"),
            ("demuxer-max-back-bytes", "2MiB"),
            ("idle", "yes"),
            ("pause", "yes"),
            ("keep-open", "yes"),
            ("hr-seek", "yes"),
            ("hr-seek-framedrop", "no"),
            ("vf", filter),
        ] {
            this.opt(key, value)?;
        }
        this.disable_optional_script_options()?;
        this.api.check(unsafe { (this.api.mpv_initialize)(raw) })?;
        Ok(this)
    }
    #[cfg(any(windows, unix))]
    pub fn open_preview(&self, path: &Path, at: f64) -> Result<i64, String> {
        if !crate::media::path_in_scope(path) || !at.is_finite() || at < 0. {
            return Err("Invalid preview request.".into());
        }
        let file = path.to_str().ok_or("Invalid name")?;
        self.start(&[
            "loadfile",
            file,
            "replace",
            "-1",
            &format!("pause=yes,start={at:.7}"),
        ])
    }
    /// Own just the useful BGR0 picture pixels. VO margins still determine
    /// cursor geometry, but are not retained with the scope sample.
    #[cfg(any(windows, unix))]
    pub fn scope_picture(&self, bounds: crate::scopes::Bounds, out: &mut Vec<u8>) -> Option<()> {
        let (w, h) = (bounds.width, bounds.height);
        if w < 2 || h < 2 || w.checked_mul(h)? > crate::scopes::MAX_VIEW_PIXELS {
            return None;
        }
        let mut result: Node = unsafe { std::mem::zeroed() };
        // mpv "window" is scaled+subtitles+osd. The "scaled" flag uses
        // the same target color pipeline and geometry, without those layers.
        self.command_inner(&["screenshot-raw", "scaled", "bgr0"], Some(&mut result))
            .ok()?;
        let result = OwnedNode(&self.api, result);
        let node = &result.1;
        let field = |key| usize::try_from(node.item(key)?.integer()?).ok();
        if field("w")? != w || field("h")? != h || node.item("format")?.as_str()? != "bgr0" {
            return None;
        }
        let stride = field("stride")?;
        if !(w * 4..=w * 4 + 4096).contains(&stride) {
            return None;
        }
        let data = node.item("data")?.preview_bytes(stride.checked_mul(h)?)?;
        bounds.picture_rows_into(data, stride, out)
    }
    #[cfg(any(windows, unix))]
    pub fn preview_picture(&self) -> Result<(i32, i32, Vec<u8>), String> {
        let mut result: Node = unsafe { std::mem::zeroed() };
        self.command_inner(&["screenshot-raw", "video", "bgr0"], Some(&mut result))?;
        let result = OwnedNode(&self.api, result);
        let node = &result.1;
        let field = |key| {
            node.item(key)
                .and_then(Node::integer)
                .and_then(|v| usize::try_from(v).ok())
        };
        let Some(w) = field("w").filter(|v| *v >= 2 && *v <= 256) else {
            return Err("Preview width is outside the supported range.".into());
        };
        let Some(h) = field("h").filter(|v| *v >= 2 && *v <= 256) else {
            return Err("Preview height is outside the supported range.".into());
        };
        let Some(stride) = field("stride").filter(|v| *v >= w * 4 && *v <= 2048) else {
            return Err("Preview stride is outside the supported range.".into());
        };
        if node.item("format").and_then(Node::as_str) != Some("bgr0") {
            return Err("Unexpected preview pixel format.".into());
        }
        let image = node
            .item("data")
            .and_then(|data| data.preview_bytes(stride * h))
            .ok_or("Incomplete preview image.")?;
        let mut out = Vec::with_capacity(w * h * 4);
        for row in image.chunks_exact(stride) {
            out.extend_from_slice(&row[..w * 4]);
        }
        Ok((w as i32, h as i32, out))
    }
    /// The picture shown now as tightly packed BGR0 rows, for the
    /// clipboard. `what` is mpv's screenshot mode ("video" or "subtitles").
    #[cfg(any(windows, unix))]
    pub fn frame_bgr0(&self, what: &str) -> Result<(usize, usize, Vec<u8>), String> {
        let unreadable = || "Couldn't read the current frame.".to_string();
        let mut result: Node = unsafe { std::mem::zeroed() };
        self.command_inner(&["screenshot-raw", what, "bgr0"], Some(&mut result))
            .map_err(|_| unreadable())?;
        let result = OwnedNode(&self.api, result);
        let node = &result.1;
        let field = |key| usize::try_from(node.item(key)?.integer()?).ok();
        let (w, h, stride) = (
            field("w").ok_or_else(unreadable)?,
            field("h").ok_or_else(unreadable)?,
            field("stride").ok_or_else(unreadable)?,
        );
        if node.item("format").and_then(Node::as_str) != Some("bgr0")
            || w == 0
            || h == 0
            || w.checked_mul(h)
                .is_none_or(|n| n > crate::letterbox::MAX_PIXELS)
            || !(w * 4..=w * 4 + 4096).contains(&stride)
        {
            return Err(unreadable());
        }
        let data = node
            .item("data")
            .and_then(|d| d.preview_bytes(stride.checked_mul(h)?))
            .ok_or_else(unreadable)?;
        let mut out = Vec::with_capacity(w * h * 4);
        for row in data.chunks_exact(stride) {
            out.extend_from_slice(&row[..w * 4]);
        }
        Ok((w, h, out))
    }
    /// Measure black bars in the decoded picture currently shown. Rotated
    /// pictures are refused (see `letterbox::source_crop`).
    pub fn letterbox_frame(&self) -> Result<crate::letterbox::Measured, &'static str> {
        if !self.get("video-crop").is_empty() {
            return Err("Reset the crop to measure the full frame again.");
        }
        let size = |key| {
            self.number(key)
                .filter(|v| (1.0..=65_536.).contains(v))
                .map(|v| v as u32)
        };
        let geometry = crate::letterbox::Geometry {
            // What the video output receives: a filter such as the HDR tone
            // map can shrink the decoded picture, and mpv crops after filters.
            source_w: size("video-out-params/w")
                .or_else(|| size("width"))
                .ok_or("No decoded picture to measure yet.")?,
            source_h: size("video-out-params/h")
                .or_else(|| size("height"))
                .ok_or("No decoded picture to measure yet.")?,
            display_w: size("dwidth").ok_or("No decoded picture to measure yet.")?,
            display_h: size("dheight").ok_or("No decoded picture to measure yet.")?,
            rotation: self.number("video-params/rotate").unwrap_or_default() as i64,
        };
        if geometry.rotation.rem_euclid(360) != 0 {
            return Err("Crop is available only for unrotated video.");
        }
        let mut result: Node = unsafe { std::mem::zeroed() };
        self.command_inner(&["screenshot-raw", "video", "bgr0"], Some(&mut result))
            .map_err(|_| "Couldn't read the current frame. Try again after it appears.")?;
        let result = OwnedNode(&self.api, result);
        let node = &result.1;
        let field = |key| usize::try_from(node.item(key)?.integer()?).ok();
        let unreadable = "The current frame has an unexpected format.";
        let (w, h, stride) = (
            field("w").ok_or(unreadable)?,
            field("h").ok_or(unreadable)?,
            field("stride").ok_or(unreadable)?,
        );
        if node.item("format").and_then(Node::as_str) != Some("bgr0")
            || w.checked_mul(h)
                .is_none_or(|n| n > crate::letterbox::MAX_PIXELS)
            || !(w * 4..=w * 4 + 4096).contains(&stride)
        {
            return Err(unreadable);
        }
        let data = node
            .item("data")
            .and_then(|d| d.preview_bytes(stride.checked_mul(h)?))
            .ok_or(unreadable)?;
        let profile = crate::letterbox::Profile::measure(data, w, h, stride).ok_or(unreadable)?;
        Ok(crate::letterbox::Measured { profile, geometry })
    }
    #[cfg(any(windows, unix))]
    pub fn with_pq_picture<T>(
        &self,
        w: usize,
        h: usize,
        analyse: impl FnOnce(usize, &[u8]) -> Option<T>,
    ) -> Option<T> {
        if !crate::source_pq::supported_size(w, h) {
            return None;
        }
        let mut result: Node = unsafe { std::mem::zeroed() };
        self.command_inner(&["screenshot-raw", "video", "rgba64"], Some(&mut result))
            .ok()?;
        let result = OwnedNode(&self.api, result);
        let node = &result.1;
        let n = |key| usize::try_from(node.item(key)?.integer()?).ok();
        if n("w")? != w || n("h")? != h || node.item("format")?.as_str()? != "rgba64" {
            return None;
        }
        let stride = n("stride")?;
        if !(w * 8..=w * 8 + 4096).contains(&stride) {
            return None;
        }
        let data = node.item("data")?.preview_bytes(stride.checked_mul(h)?)?;
        analyse(stride, data)
    }
    fn option_status(&self, k: &str, v: &str) -> i32 {
        let key = CString::new(k).unwrap();
        let value = CString::new(v).unwrap();
        unsafe { (self.api.mpv_set_option_string)(self.raw, key.as_ptr(), value.as_ptr()) }
    }
    fn opt(&self, k: &str, v: &str) -> Result<(), String> {
        self.api
            .check(self.option_status(k, v))
            .map_err(|e| format!("{k}={v}: {e}"))
    }
    fn disable_optional_script_options(&self) -> Result<(), String> {
        // Lua-free libmpv omits these built-ins; other initialization errors
        // and the mandatory config/playlist/sidecar options remain strict.
        const MPV_ERROR_OPTION_NOT_FOUND: i32 = -5;
        for name in [
            "ytdl",
            "osc",
            "load-stats-overlay",
            "load-console",
            "load-select",
            "load-positioning",
            "load-commands",
            "load-auto-profiles",
        ] {
            let rc = self.option_status(name, "no");
            if rc != MPV_ERROR_OPTION_NOT_FOUND {
                self.api
                    .check(rc)
                    .map_err(|error| format!("{name}=no: {error}"))?;
            }
        }
        Ok(())
    }
    /// `wake` runs on one of mpv's threads whenever events are waiting. It
    /// may only signal; calling mpv from it is not allowed.
    #[cfg(unix)]
    pub fn wake_with(&self, wake: unsafe extern "C" fn(*mut c_void)) {
        unsafe {
            (self.api.mpv_set_wakeup_callback)(self.raw, Some(wake), std::ptr::null_mut());
        }
    }
    pub fn observe(&self, id: u64, k: &str) -> Result<(), String> {
        let key = CString::new(k).unwrap();
        // Target gamma is invalidated each playback tick. Observe its actual
        // value, not each invalidation, to avoid querying full media info per frame.
        let format = i32::from(k == "video-target-params/gamma");
        self.api
            .check(unsafe { (self.api.mpv_observe_property)(self.raw, id, key.as_ptr(), format) })
    }
    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        self.command_inner(args, None)
    }
    /// Queue a command without waiting for it. Completion arrives as an
    /// MPV_EVENT_COMMAND_REPLY (5) carrying `reply` as its userdata.
    #[cfg(windows)]
    pub fn command_async(&self, reply: u64, args: &[&str]) -> Result<(), String> {
        let strings = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "Invalid command data")?;
        let mut ptrs: Vec<*const c_char> = strings.iter().map(|x| x.as_ptr()).collect();
        ptrs.push(ptr::null());
        // libmpv copies the arguments before this returns.
        self.api
            .check(unsafe { (self.api.mpv_command_async)(self.raw, reply, ptrs.as_ptr()) })
            .map_err(|e| format!("{}: {e}", args.first().unwrap_or(&"command")))
    }
    fn command_inner(&self, args: &[&str], result: Option<&mut Node>) -> Result<(), String> {
        let strings = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "Invalid command data")?;
        let mut ptrs: Vec<*const c_char> = strings.iter().map(|x| x.as_ptr()).collect();
        ptrs.push(ptr::null());
        self.api
            .check(unsafe {
                if let Some(result) = result {
                    (self.api.mpv_command_ret)(self.raw, ptrs.as_ptr(), result)
                } else {
                    (self.api.mpv_command)(self.raw, ptrs.as_ptr())
                }
            })
            .map_err(|e| format!("{}: {e}", args.first().unwrap_or(&"command")))
    }
    fn start(&self, args: &[&str]) -> Result<i64, String> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            // Older distro libmpv 2.x can play files without a returned ID.
            self.command(args)?;
            Ok(0)
        }
        #[cfg(windows)]
        {
            let mut result = Node {
                value: NodeValue { integer: 0 },
                format: 0,
            };
            self.command_inner(args, Some(&mut result))?;
            let owned = OwnedNode(&self.api, result);
            owned
                .1
                .item("playlist_entry_id")
                .and_then(Node::integer)
                .ok_or_else(|| "Playback did not confirm the requested media.".into())
        }
    }
    #[cfg(not(windows))]
    pub fn open_at(&self, p: &Path, resume: Option<f64>, pause: bool) -> Result<i64, String> {
        if !crate::media::explicit_file(p) {
            return Err("Choose an existing local media file.".into());
        }
        self.open_checked(p, resume, pause)
    }
    #[cfg(windows)]
    pub fn open_identified(
        &self,
        p: &Path,
        resume: Option<(f64, crate::core::Identity)>,
        pause: bool,
    ) -> Result<(i64, Option<crate::core::Identity>), String> {
        let metadata =
            crate::media::explicit_metadata(p).ok_or("Choose an existing local media file.")?;
        let identity = crate::core::Identity::from_metadata(&metadata);
        // A saved time applies only to the exact bytes it was recorded for.
        let resume = resume
            .filter(|(_, saved)| identity.is_some_and(|now| now.resumes(saved)))
            .map(|(at, _)| at);
        Ok((self.open_checked(p, resume, pause)?, identity))
    }
    fn open_checked(&self, p: &Path, resume: Option<f64>, pause: bool) -> Result<i64, String> {
        let file = p.to_str().ok_or("Invalid file name")?;
        // loadfile returns before the previous file has unloaded. Bind the
        // requested pause state to this entry so the old file's keep-open
        // pause cannot become the new file's initial state.
        let pause_opt = if pause { "pause=yes" } else { "pause=no" };
        if let Some(at) = resume.filter(|at| at.is_finite() && *at >= 5.) {
            self.start(&[
                "loadfile",
                file,
                "replace",
                "-1",
                &format!("{pause_opt},start={at:.7}"),
            ])
        } else {
            self.start(&["loadfile", file, "replace", "-1", pause_opt])
        }
    }
    pub fn open_stream(
        &self,
        stream: &crate::media::StreamUrl,
        pause: bool,
    ) -> Result<i64, String> {
        // Playback of direct HTTP(S) media is opt-in. Keep nested references,
        // scripts, automatic local sidecars, and unsafe playlists turned off.
        const OPTIONS: &str =
            "tls-verify=yes,autoload-files=no,load-unsafe-playlists=no,access-references=no";
        let pause_opt = if pause { "pause=yes" } else { "pause=no" };
        self.start(&[
            "loadfile",
            stream.as_str(),
            "replace",
            "-1",
            &format!("{OPTIONS},{pause_opt}"),
        ])
        .map_err(|_| "Could not start this network stream.".into())
    }
    pub fn set(&self, key: &str, val: &str) -> Result<(), String> {
        self.command(&["set", key, val])
    }
    pub fn get(&self, k: &str) -> String {
        let key = CString::new(k).unwrap();
        unsafe {
            let p = (self.api.mpv_get_property_string)(self.raw, key.as_ptr());
            if p.is_null() {
                return String::new();
            }
            let value = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.mpv_free)(p.cast());
            value
        }
    }
    pub fn read_node<T>(&self, k: &str, read: impl FnOnce(&Node) -> T) -> Option<T> {
        let key = CString::new(k).ok()?;
        let mut out = Node {
            value: NodeValue { integer: 0 },
            format: 0,
        };
        let rc = unsafe {
            (self.api.mpv_get_property)(self.raw, key.as_ptr(), 6, ptr::from_mut(&mut out).cast())
        };
        if rc < 0 {
            return None;
        }
        let owned = OwnedNode(&self.api, out);
        Some(read(&owned.1))
    }
    /// Sound outputs mpv can use, "auto" first, as (name, description).
    /// At most 64, with long descriptions cut.
    pub fn audio_devices(&self) -> Vec<(String, String)> {
        self.read_node("audio-device-list", |list| {
            list.array()
                .iter()
                .take(64)
                .filter_map(|row| {
                    let name = row.item("name")?.as_str()?;
                    if name.is_empty() || name.len() > 512 {
                        return None;
                    }
                    let about = row
                        .item("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or(name);
                    let about: String =
                        about.chars().filter(|c| !c.is_control()).take(80).collect();
                    Some((
                        name.to_owned(),
                        if about.is_empty() {
                            name.to_owned()
                        } else {
                            about
                        },
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
    }
    pub fn number(&self, k: &str) -> Option<f64> {
        let key = CString::new(k).unwrap();
        let mut val = 0.0f64;
        let rc = unsafe {
            (self.api.mpv_get_property)(self.raw, key.as_ptr(), 5, ptr::from_mut(&mut val).cast())
        };
        (rc >= 0 && val.is_finite()).then_some(val)
    }
    pub fn flag(&self, k: &str) -> bool {
        let key = CString::new(k).unwrap();
        let mut val = 0i32;
        unsafe {
            (self.api.mpv_get_property)(self.raw, key.as_ptr(), 3, ptr::from_mut(&mut val).cast())
                >= 0
                && val != 0
        }
    }
}
#[cfg(windows)]
fn native_shader_cache(p: &Player, trace: bool, vulkan_lab: bool) {
    use std::path::PathBuf;
    // libmpv has config disabled. Give libplacebo's shader cache a bounded,
    // stable local path. It stores compiled code, never paths, URLs or frames.
    let lab = trace
        .then(|| std::env::var_os("FIO_LAB_SHADER_DIR"))
        .flatten()
        .map(PathBuf::from);
    let cache = lab.or_else(|| {
        std::env::var_os("LOCALAPPDATA").map(|p| {
            PathBuf::from(p)
                .join("FioPlayer")
                .join("ShaderCache")
                .join(if vulkan_lab {
                    "mpv042-vk1"
                } else {
                    "mpv042-d3d11-1"
                })
        })
    });
    if let Some(dir) = cache.filter(|d| d.is_absolute() && std::fs::create_dir_all(d).is_ok())
        && let Some(path) = dir.to_str()
    {
        let _ = p.opt("gpu-shader-cache-dir", path);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe { (self.api.mpv_terminate_destroy)(self.raw) }
    }
}

//! A GTK-owned video surface. libmpv never receives a window ID: the
//! same GtkGLArea works under native Wayland and X11. The Cairo fallback
//! is also the exact software render path used by the optical probe.
use super::ffi::*;
#[cfg(target_os = "macos")]
use crate::macos::{get_proc, glBindFramebuffer, glGetIntegerv, glReadPixels};
use crate::mpv::{Api, Param, Player};
use std::{
    ptr::{self, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub static REDRAW: AtomicBool = AtomicBool::new(true);
/// A software frame scheduled with [`Surface::frame_due`] has reached its time.
pub static DUE: AtomicBool = AtomicBool::new(false);
unsafe extern "C" fn due(_: Ptr) -> i32 {
    DUE.store(true, Ordering::Release);
    0 // G_SOURCE_REMOVE
}
/// `mpv_render_frame_info`.
#[repr(C)]
#[derive(Default)]
struct FrameInfo {
    flags: u64,
    target_time: i64,
}
/// Wait until `target`, clamped so a bad timestamp can't stall the picture;
/// `None` when the frame is due now. `now` is `mpv_get_time_us`. libmpv 0.37
/// reports `target` in nanoseconds despite its documentation, so take
/// whichever unit lands nearer to now.
pub(super) fn frame_wait(target: i64, now: i64) -> Option<Duration> {
    if target <= 0 || now <= 0 {
        return None;
    }
    let us = [target, target / 1_000]
        .into_iter()
        .min_by_key(|t| t.abs_diff(now))?;
    let ahead = us.checked_sub(now)?;
    (ahead >= 1_500).then(|| Duration::from_micros(ahead.min(250_000) as u64))
}
unsafe extern "C" fn wake(_: Ptr) {
    REDRAW.store(true, Ordering::Release);
    // Only GLib's documented thread-safe wakeup, never GTK or mpv here.
    unsafe { g_main_context_wakeup(null_mut()) };
}
#[repr(C)]
struct GlInit {
    get_proc: unsafe extern "C" fn(Ptr, Str) -> Ptr,
    data: Ptr,
}
#[cfg(target_os = "linux")]
unsafe extern "C" fn get_proc(_: Ptr, name: Str) -> Ptr {
    unsafe {
        if eglGetCurrentContext().is_null() {
            glXGetProcAddressARB(name)
        } else {
            eglGetProcAddress(name)
        }
    }
}
fn param<T>(kind: i32, data: &mut T) -> Param {
    Param {
        kind,
        data: ptr::from_mut(data).cast(),
    }
}
fn stop() -> Param {
    Param {
        kind: 0,
        data: null_mut(),
    }
}
fn api_type(gl: bool) -> Param {
    Param {
        kind: 1,
        data: if gl { c"opengl" } else { c"sw" }
            .as_ptr()
            .cast_mut()
            .cast(),
    }
}

struct Context {
    api: Arc<Api>,
    handle: Ptr,
    area: Ptr,
    surface: Ptr,
    size: (i32, i32),
    handler: usize,
    gl: bool,
    failed: bool,
    frames: u64,
    sample: bool,
    color_pixels: usize,
    last_color: Option<u64>,
    changed_samples: u64,
    /// Frame Lab wipe: paint only right of this fraction of the width.
    clip_from: Option<f64>,
    /// Frame Lab: B is outside its own timeline, so paint black, not a stale frame.
    dark: bool,
    /// `--bench` only: (start, duration) of each paint on the GTK thread, in ms.
    paint_ms: Option<Vec<(f64, f32)>>,
    created: Instant,
}
impl Context {
    fn new(p: &Player, area: Ptr, gl: bool) -> Result<Box<Self>, String> {
        let mut ctx = null_mut();
        let mut init = GlInit {
            get_proc,
            data: null_mut(),
        };
        let mut args = [api_type(gl), stop(), stop(), stop()];
        unsafe {
            if gl {
                gtk_gl_area_make_current(area);
                if !gtk_gl_area_get_error(area).is_null() {
                    return Err("OpenGL isn't available.".into());
                }
                args[1] = param(2, &mut init);
                #[cfg(target_os = "linux")]
                {
                    let d = gdk_display_get_default();
                    if g_type_check_instance_is_a(d, gdk_wayland_display_get_type()) != 0 {
                        args[2] = Param {
                            kind: 9,
                            data: gdk_wayland_display_get_wl_display(d),
                        };
                    } else if g_type_check_instance_is_a(d, gdk_x11_display_get_type()) != 0 {
                        args[2] = Param {
                            kind: 8,
                            data: gdk_x11_display_get_xdisplay(d),
                        };
                    }
                }
            }
            p.api.check((p.api.mpv_render_context_create)(
                &mut ctx,
                p.raw,
                args.as_mut_ptr(),
            ))?;
            if ctx.is_null() {
                return Err("libmpv did not return a video context.".into());
            }
            let mut this = Box::new(Self {
                api: p.api.clone(),
                handle: ctx,
                area,
                surface: null_mut(),
                size: (0, 0),
                handler: 0,
                gl,
                failed: false,
                frames: 0,
                sample: false,
                color_pixels: 0,
                last_color: None,
                changed_samples: 0,
                clip_from: None,
                dark: false,
                paint_ms: None,
                created: Instant::now(),
            });
            if !area.is_null() {
                let data = ptr::from_mut(this.as_mut()).cast();
                this.handler = g_signal_connect_data(
                    area,
                    if gl { c"render" } else { c"draw" }.as_ptr(),
                    draw as *const (),
                    data,
                    null_mut(),
                    0,
                );
            }
            (p.api.mpv_render_context_set_update_callback)(ctx, Some(wake), null_mut());
            Ok(this)
        }
    }
    fn render(&self, params: &mut [Param]) -> Result<(), String> {
        unsafe {
            (self.api.mpv_render_context_update)(self.handle);
            self.api.check((self.api.mpv_render_context_render)(
                self.handle,
                params.as_mut_ptr(),
            ))
        }
    }
    fn software(&mut self, w: i32, h: i32, scale: i32) -> Result<Ptr, String> {
        if !(1..=16384).contains(&w)
            || !(1..=16384).contains(&h)
            || i64::from(w) * i64::from(h) > 40_000_000
        {
            return Err("Unsupported frame size.".into());
        }
        unsafe {
            if self.size != (w, h) || self.surface.is_null() {
                if !self.surface.is_null() {
                    cairo_surface_destroy(self.surface);
                }
                self.surface = cairo_image_surface_create(1, w, h);
                self.size = (w, h);
            }
            if self.surface.is_null() || cairo_surface_status(self.surface) != 0 {
                return Err("Could not allocate the video surface.".into());
            }
            cairo_surface_set_device_scale(self.surface, scale as f64, scale as f64);
            cairo_surface_flush(self.surface);
            let data = cairo_image_surface_get_data(self.surface);
            let mut stride = cairo_image_surface_get_stride(self.surface) as usize;
            if data.is_null() || stride < 4 * w as usize {
                return Err("Invalid video surface.".into());
            }
            let mut size = [w, h];
            // Never wait for the frame's display time on the GTK thread: the
            // main loop already scheduled this paint for that time.
            let mut block = 0i32;
            let fmt = if cfg!(target_endian = "little") {
                c"bgr0"
            } else {
                c"0rgb"
            };
            self.render(&mut [
                param(17, &mut size),
                Param {
                    kind: 18,
                    data: fmt.as_ptr().cast_mut().cast(),
                },
                param(19, &mut stride),
                Param { kind: 20, data },
                param(12, &mut block),
                stop(),
            ])?;
            cairo_surface_mark_dirty(self.surface);
            Ok(data)
        }
    }
    /// Test-only, opt-in inspection of one central strip of the supplied
    /// chromatic marker fixture. Text or a black surface must not pass.
    fn sample_strip(&mut self, strip: &[u8]) {
        let count = strip
            .chunks_exact(4)
            .filter(|px| {
                let (r, g, b) = (px[0], px[1], px[2]);
                r.max(g).max(b) - r.min(g).min(b) > 100
            })
            .count();
        self.color_pixels = count;
        if count > 12 {
            let signature = strip
                .chunks_exact(4)
                .fold(0xcbf29ce484222325u64, |hash, px| {
                    let rgb = u64::from(px[0]) << 16 | u64::from(px[1]) << 8 | u64::from(px[2]);
                    (hash ^ rgb).wrapping_mul(0x100000001b3)
                });
            if self
                .last_color
                .is_some_and(|previous| previous != signature)
            {
                self.changed_samples = self.changed_samples.saturating_add(1);
            }
            self.last_color = Some(signature);
        }
    }
    fn read_gl_strip(&mut self, w: i32, h: i32) -> Result<(), String> {
        if !(1..=16384).contains(&w) || h < 1 {
            return Err("Invalid probe width.".into());
        }
        // glReadPixels can write through a PBO or past a tightly-packed
        // slice when GTK/GL state differs. Fail closed in either case.
        for param in [0x88ed, 0x0d02, 0x0d03, 0x0d04, 0x0d05] {
            let mut v = -1;
            unsafe {
                glGetIntegerv(param, &mut v);
            }
            if (param == 0x0d05 && !matches!(v, 1 | 2 | 4)) || (param != 0x0d05 && v != 0) {
                return Err("Unexpected OpenGL pixel packing.".into());
            }
        }
        let mut row = vec![0u8; w as usize * 4];
        unsafe {
            glReadPixels(0, h / 2, w, 1, 0x1908, 0x1401, row.as_mut_ptr().cast());
        }
        self.sample_strip(&row);
        Ok(())
    }
    fn paint(&mut self, cr: Ptr) -> Result<(), String> {
        unsafe {
            let scale = gtk_widget_get_scale_factor(self.area).max(1);
            let w = gtk_widget_get_allocated_width(self.area).saturating_mul(scale);
            let h = gtk_widget_get_allocated_height(self.area).saturating_mul(scale);
            if w < 1 || h < 1 {
                return Ok(());
            }
            if self.gl {
                let mut fbo = 0i32;
                glGetIntegerv(0x8ca6, &mut fbo);
                let mut target = [fbo, w, h, 0];
                let mut flip = 1i32;
                let mut block = 1i32;
                let result = self.render(&mut [
                    param(3, &mut target),
                    param(4, &mut flip),
                    param(12, &mut block),
                    stop(),
                ]);
                glBindFramebuffer(0x8d40, fbo as u32);
                result?;
                if self.sample {
                    self.read_gl_strip(w, h)?;
                }
            } else {
                let data = self.software(w, h, scale)?;
                if self.sample {
                    let stride = cairo_image_surface_get_stride(self.surface) as usize;
                    let pixels = std::slice::from_raw_parts(
                        data.cast::<u8>().add((h as usize / 2) * stride),
                        w as usize * 4,
                    );
                    self.sample_strip(pixels);
                }
                let seam = self.clip_from.map(|from| {
                    let lw = f64::from(w) / f64::from(scale);
                    let lh = f64::from(h) / f64::from(scale);
                    let x = (lw * from.clamp(0., 1.)).round();
                    cairo_rectangle(cr, x, 0., lw - x, lh);
                    cairo_clip(cr);
                    (x, lh)
                });
                if self.dark {
                    cairo_set_source_rgba(cr, 0., 0., 0., 1.);
                } else {
                    cairo_set_source_surface(cr, self.surface, 0., 0.);
                }
                cairo_paint(cr);
                // A thin seam so the wipe position is visible on flat pictures.
                if let Some((x, lh)) = seam {
                    cairo_reset_clip(cr);
                    cairo_set_source_rgba(cr, 0.51, 0.96, 0.85, 0.9);
                    cairo_rectangle(cr, x - 1., 0., 2., lh);
                    cairo_fill(cr);
                }
            }
            Ok(())
        }
    }
}
unsafe extern "C" fn draw(_area: Ptr, context: Ptr, data: Ptr) -> i32 {
    // This callback runs only on the GUI thread. The stable Box allocation
    // lives until after signal disconnection, before GTK destroys the area.
    let ctx = unsafe { &mut *data.cast::<Context>() };
    if !ctx.failed {
        let began = std::time::Instant::now();
        let painted = ctx.paint(context);
        if let Some(times) = &mut ctx.paint_ms
            && times.len() < 1_000_000
        {
            times.push((
                began.duration_since(ctx.created).as_secs_f64() * 1000.,
                began.elapsed().as_secs_f32() * 1000.,
            ));
        }
        if painted.is_err() {
            ctx.failed = true;
        } else {
            ctx.frames = ctx.frames.saturating_add(1);
        }
    }
    1
}
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            if self.handler != 0 {
                g_signal_handler_disconnect(self.area, self.handler);
            }
            if self.gl {
                gtk_gl_area_make_current(self.area);
            }
            (self.api.mpv_render_context_set_update_callback)(self.handle, None, null_mut());
            (self.api.mpv_render_context_free)(self.handle);
            if !self.surface.is_null() {
                cairo_surface_destroy(self.surface);
            }
        }
    }
}

pub struct Surface(Box<Context>);
impl Surface {
    pub fn new(p: &Player, gl: Ptr, cpu: Ptr, software: bool) -> Result<Self, String> {
        if !software {
            unsafe {
                // GTK's GLX core profile can paint subtitles on black video
                // with Mesa. Prefer ES3 here; macOS requires desktop GL.
                #[cfg(target_os = "linux")]
                {
                    gtk_gl_area_set_use_es(gl, 1);
                    gtk_gl_area_set_required_version(gl, 3, 0);
                }
                #[cfg(target_os = "macos")]
                gtk_gl_area_set_required_version(gl, 3, 2);
                gtk_gl_area_set_auto_render(gl, 0);
                gtk_widget_show(gl);
                gtk_widget_realize(gl);
            }
            if let Ok(ctx) = Context::new(p, gl, true) {
                return Ok(Self(ctx));
            }
        }
        unsafe {
            gtk_widget_set_visible(gl, 0);
            gtk_widget_show(cpu);
        }
        p.set("hwdec", "no")?;
        super::turn::software(p)?;
        Ok(Self(Context::new(p, cpu, false)?))
    }
    /// A second, software-only surface (Frame Lab's B) in its own area.
    pub fn software(p: &Player, area: Ptr) -> Result<Self, String> {
        p.set("hwdec", "no")?;
        super::turn::software(p)?;
        Ok(Self(Context::new(p, area, false)?))
    }
    /// Draw a software surface in another area. The render context stays: mpv
    /// gives up on a playing file's video when its context is freed.
    pub fn move_to(&mut self, area: Ptr) {
        let ctx = self.0.as_mut();
        if ctx.gl || ctx.area == area {
            return;
        }
        unsafe {
            if ctx.handler != 0 {
                g_signal_handler_disconnect(ctx.area, ctx.handler);
            }
            ctx.area = area;
            ctx.handler = g_signal_connect_data(
                area,
                c"draw".as_ptr(),
                draw as *const (),
                ptr::from_mut(ctx).cast(),
                null_mut(),
                0,
            );
        }
    }
    /// After an update callback: how long until the next software frame
    /// should be shown. A timer then sets [`DUE`]. OpenGL keeps mpv's own
    /// blocking timing, so it always paints now.
    pub fn frame_due(&self) -> Option<Duration> {
        let ctx = &self.0;
        if ctx.gl || ctx.failed {
            return None;
        }
        unsafe {
            let flags = (ctx.api.mpv_render_context_update)(ctx.handle);
            if flags & 1 == 0 {
                return None;
            }
            let mut info = FrameInfo::default();
            if (ctx.api.mpv_render_context_get_info)(ctx.handle, param(11, &mut info)) < 0
                || info.flags & 1 == 0
            {
                return None;
            }
            frame_wait(info.target_time, (ctx.api.mpv_get_time_us)(ctx.handle))
        }
    }
    /// Paint the scheduled frame when `wait` has passed.
    pub fn schedule(wait: Duration) {
        let ms = u32::try_from(wait.as_millis()).unwrap_or(250).max(1);
        unsafe {
            g_timeout_add(ms, due, null_mut());
        }
    }
    pub fn set_clip(&mut self, from: Option<f64>) {
        self.0.clip_from = from;
    }
    /// Returns true when the state changed and the area needs a redraw.
    pub fn set_dark(&mut self, dark: bool) -> bool {
        std::mem::replace(&mut self.0.dark, dark) != dark
    }
    pub fn time_paints(&mut self) {
        self.0.paint_ms = Some(Vec::new());
    }
    pub fn paint_times(&self) -> &[(f64, f32)] {
        self.0.paint_ms.as_deref().unwrap_or_default()
    }
    pub fn test_color(&mut self) {
        self.0.sample = true;
    }
    pub fn color_pixels(&self) -> usize {
        self.0.color_pixels
    }
    pub fn changed_samples(&self) -> u64 {
        self.0.changed_samples
    }
    pub fn mapped(&self) -> bool {
        unsafe { gtk_widget_get_mapped(self.0.area) != 0 }
    }
    pub fn draws(&self) -> u64 {
        self.0.frames
    }
    pub fn failed(&self) -> bool {
        self.0.failed
    }
    pub fn gl(&self) -> bool {
        self.0.gl
    }
    pub fn refresh(&self) {
        let area = self.0.area;
        unsafe {
            if gtk_widget_get_mapped(area) == 0 {
                return;
            }
            if self.0.gl {
                gtk_gl_area_queue_render(area)
            } else {
                gtk_widget_queue_draw(area)
            }
        }
    }
}

pub fn probe(p: &Player, path: &std::path::Path) -> Result<(), String> {
    super::turn::software(p)?;
    let mut ctx = Context::new(p, null_mut(), false)?;
    p.open_at(path, None, true)?;
    let mut state = 0;
    let mut loaded = false;
    let by = Instant::now() + Duration::from_secs(12);
    while Instant::now() < by {
        let event = unsafe { &*(p.api.mpv_wait_event)(p.raw, 0.012) };
        match event.id {
            // Duration can be available as soon as the demuxer opens,
            // before seek commands are accepted by the player core.
            8 => loaded = true, // MPV_EVENT_FILE_LOADED
            1 => return Err("The probe player shut down before decoding.".into()),
            _ => {}
        }
        if state == 0 && loaded && p.get("seekable") == "yes" && p.number("time-pos").is_some() {
            // Let the offscreen renderer consume the first paused frame
            // before requesting the exact marker seek.
            ctx.software(640, 360, 1)?;
            p.command(&["seek", "3.040", "absolute+exact"])?;
            state = 1;
        }
        if state != 0 {
            let expected = 75 + state;
            let at = p.number("time-pos").unwrap_or_default();
            let pixels = ctx.software(640, 360, 1)?.cast::<u32>();
            let mut id = 0;
            // cairo RGB24 is a native-endian 0x00RRGGBB word.
            let stride = unsafe { cairo_image_surface_get_stride(ctx.surface) } as usize / 4;
            for i in 0..10 {
                if unsafe { *pixels.add(327 * stride + 68 + i * 55) } & 255 >= 128 {
                    id |= 1 << i;
                }
            }
            if id == expected && (at - f64::from(expected) * 0.04).abs() < 0.0001 {
                if state == 2 {
                    println!(
                        "{}",
                        serde_json::json!({"platform":std::env::consts::OS,"render":"software-offscreen","decoded_frames":[76,77],"seconds":[3.04,3.08],"mpv":p.get("mpv-version")})
                    );
                    return Ok(());
                }
                p.command(&["frame-step"])?;
                state = 2;
            }
        }
    }
    Err(format!(
        "The frame check did not match the CFR marker fixture (loaded={loaded}, stage={state}, seekable={}, time-pos={}).",
        p.get("seekable"),
        p.get("time-pos")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_wait_for_their_time_but_never_long() {
        assert_eq!(
            frame_wait(1_040_000, 1_000_000),
            Some(Duration::from_millis(40))
        );
        assert_eq!(frame_wait(1_001_000, 1_000_000), None);
        assert_eq!(frame_wait(900_000, 1_000_000), None);
        assert_eq!(frame_wait(0, 5_000_000), None);
        assert_eq!(
            frame_wait(1_300_000, 1_000_000),
            Some(Duration::from_millis(250))
        );
        assert_eq!(frame_wait(i64::MIN, i64::MAX), None);
        // libmpv 0.37: nanoseconds against a microsecond clock.
        assert_eq!(
            frame_wait(2_779_312_095, 2_750_248),
            Some(Duration::from_micros(29_064))
        );
        assert_eq!(frame_wait(2_945_978_730, 2_955_611), None);
    }
}

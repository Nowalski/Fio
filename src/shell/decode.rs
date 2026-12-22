//! Opt-in playback diagnostics. Do not poll or capture while the panel and
//! in-video badge are hidden. Metrics come from the active A engine only.
use super::*;
use crate::playback_stats::{ActiveDecoder, Sample};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct View {
    pub overlay: bool,
    pub prefer_gpu: Option<bool>,
    monitoring: bool,
    generation: u64,
    samples: VecDeque<Sample>,
    sampled_since_show: bool,
    window: HWND,
    badge_rect: Option<[i32; 4]>,
}

impl View {
    fn mode_ack(&mut self, current: u64, response: u64, prefer_gpu: bool, accepted: bool) -> bool {
        // hwdec is configured on the primary mpv instance, not on an individual
        // file. An accepted change still applies after a new file opens. Only
        // the old file's toast is stale. The engine delivers acks in order.
        if accepted {
            self.prefer_gpu = Some(prefer_gpu);
        }
        current == response
    }
}

const CLASS: windows_sys::core::PCWSTR = w!("Fio.DecodeOverlay.1");
const GOLD: u32 = 0xffd266;

fn monitor_needed(tool_visible: bool, overlay_visible: bool) -> bool {
    tool_visible || overlay_visible
}

fn bitrate(rate: Option<f64>) -> String {
    rate.map_or_else(
        || "Not reported".into(),
        |bps| {
            if bps >= 1_000_000. {
                format!("{:.2} Mb/s", bps / 1_000_000.)
            } else {
                format!("{:.0} kb/s", bps / 1000.)
            }
        },
    )
}
fn fps(rate: Option<f64>) -> String {
    rate.map_or_else(|| "Not reported".into(), |v| format!("{v:.2} fps"))
}
fn frames(value: Option<u64>) -> String {
    value.map_or_else(|| "Not reported".into(), |v| v.to_string())
}
fn active(sample: Option<&Sample>) -> String {
    match sample.and_then(|s| s.active_decoder.as_ref()) {
        Some(ActiveDecoder::Hardware(v)) => format!("GPU · {v}"),
        Some(ActiveDecoder::Software) => "CPU · software".into(),
        None => "Not reported".into(),
    }
}

impl App {
    pub(super) fn effective_hwdec(&self) -> bool {
        self.decode.prefer_gpu.unwrap_or(self.hardware)
    }
    fn decode_latest(&self) -> Option<&Sample> {
        if self.loaded
            && !self.loading
            && self.decode.sampled_since_show
            && self.decode.generation == self.source_generation
        {
            self.decode.samples.back()
        } else {
            None
        }
    }
    pub(super) fn can_switch_decode(&self) -> bool {
        self.loaded
            && !self.loading
            && self.info.motion_video()
            && self.stream.is_none()
            && self.compare.is_none()
            && !self.closing
    }
    pub(super) fn choose_decode(&mut self, prefer_gpu: bool) {
        if self.drawer != Drawer::Decode
            || !self.can_switch_decode()
            || self.effective_hwdec() == prefer_gpu
        {
            return;
        }
        self.set_decode_notice(
            "Switching decoder. The actual backend will appear when it is ready.",
        );
        self.engine
            .send(Command::DecodeMode(self.source_generation, prefer_gpu));
    }
    fn set_decode_notice(&mut self, text: &str) {
        self.notify(text);
    }
    pub(super) fn decode_mode_result(&mut self, tag: u64, prefer_gpu: bool, ok: bool) {
        if self.closing {
            return;
        }
        if !self
            .decode
            .mode_ack(self.source_generation, tag, prefer_gpu, ok)
        {
            if ok && self.drawer == Drawer::Decode {
                self.layout_tool();
            }
            return;
        }
        if ok {
            self.set_decode_notice(if prefer_gpu {
                "GPU preferred. Unsupported codecs or devices can use CPU."
            } else {
                "CPU decoding requested for this session."
            });
            if self.drawer == Drawer::Decode {
                self.layout_tool();
            }
        } else {
            self.set_decode_notice("Couldn't change decoding mode. The current mode was kept.");
        }
    }
    pub(super) fn receive_decode(&mut self, tag: u64, sample: Sample) {
        if self.decode.monitoring && self.loaded && !self.loading && tag == self.source_generation {
            if self.decode.generation != tag {
                self.decode.generation = tag;
                self.decode.samples.clear();
            }
            crate::playback_stats::push_sample(&mut self.decode.samples, sample);
            self.decode.sampled_since_show = true;
            if self.drawer == Drawer::Decode {
                let label = format!(
                    "Live decode and bitrate · {} · Fio",
                    active(self.decode_latest())
                );
                unsafe {
                    if text(self.tool.hwnd) != label {
                        SetWindowTextW(self.tool.hwnd, wide(&label).as_ptr());
                    }
                }
                self.repaint_tool();
            }
            if !self.decode.window.is_null() && self.decode.overlay {
                unsafe {
                    InvalidateRect(self.decode.window, null(), 0);
                }
            }
        }
    }
    pub(super) fn toggle_decode_overlay(&mut self) {
        if self.drawer != Drawer::Decode {
            return;
        }
        self.decode.overlay = !self.decode.overlay;
        self.sync_decode_view();
        self.layout_tool();
    }
    pub(super) fn sync_decode_view(&mut self) {
        unsafe {
            let usable = !self.closing && self.compare.is_none() && IsIconic(self.hwnd) == 0;
            let (left, top, width, height) = self.picture_frame();
            let show = usable
                && self.decode.overlay
                && self.loaded
                && !self.loading
                && self.info.motion_video()
                && !self.mini
                && width >= 300
                && height >= 146;
            let tool_visible = usable
                && self.drawer == Drawer::Decode
                && IsWindowVisible(self.tool.hwnd) != 0
                && IsIconic(self.tool.hwnd) == 0;
            let wanted = monitor_needed(tool_visible, show);
            if wanted != self.decode.monitoring {
                self.decode.monitoring = wanted;
                if !wanted {
                    self.decode.sampled_since_show = false;
                }
                self.engine.send(Command::WatchDecode(wanted));
            }
            if !show {
                self.decode.badge_rect = None;
                if !self.decode.window.is_null() {
                    ShowWindow(self.decode.window, SW_HIDE);
                }
                return;
            }
            if self.decode.window.is_null() {
                let module = GetModuleHandleW(null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: module,
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                self.decode.window = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                    CLASS,
                    w!("Live decode overlay"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    self.hwnd,
                    null_mut(),
                    module,
                    null(),
                );
                if self.decode.window.is_null() {
                    self.decode.overlay = false;
                    return;
                }
            }
            // An owned native popup is composed independently from the
            // video swapchain. A GDI child can sit behind mpv's picture even
            // when Windows reports it visible.
            let mut origin = POINT {
                x: px(left + 14, self.dpi),
                y: px(
                    top + if IsWindowVisible(self.ctrl(SCENE_SKIP)) != 0 {
                        72
                    } else {
                        14
                    },
                    self.dpi,
                ),
            };
            if ClientToScreen(self.hwnd, &mut origin) == 0 {
                return;
            }
            let size = [
                origin.x,
                origin.y,
                px((width - 28).min(345), self.dpi),
                px(63, self.dpi),
            ];
            if self.decode.badge_rect != Some(size) || IsWindowVisible(self.decode.window) == 0 {
                self.decode.badge_rect = Some(size);
                SetWindowPos(
                    self.decode.window,
                    HWND_TOP,
                    size[0],
                    size[1],
                    size[2],
                    size[3],
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                );
                InvalidateRect(self.decode.window, null(), 0);
            }
        }
    }

    pub(super) fn paint_decode_tool(&self, p: &Canvas, x: i32, a: i32) {
        use crate::playback_stats::HISTORY_WINDOW;
        let s = self.decode_latest();
        let metric = |y, label, value: &str| {
            p.label([x, y, a / 2, 22], label, 13, 450, MUTED, LEFT);
            p.mono([x + a / 2, y, a / 2, 22], value, 12, TEXT, RIGHT);
        };
        metric(83, "Active decoder", &active(s));
        p.eyebrow([x, 170, a, 18], "Recent input estimates", ACCENT, LEFT);
        p.label(
            [x, 191, a / 2, 22],
            &format!("Video  {}", bitrate(s.and_then(|v| v.video_bitrate_bps))),
            13,
            550,
            ACCENT,
            LEFT,
        );
        p.label(
            [x + a / 2, 191, a / 2, 22],
            &format!("Audio  {}", bitrate(s.and_then(|v| v.audio_bitrate_bps))),
            13,
            550,
            GOLD,
            RIGHT,
        );
        p.fill(x, 221, a, 93, BLACK);
        for row in [222, 244, 267, 290, 313] {
            p.fill(x, row, a, 1, LINE);
        }
        let rows = s.map(|_| &self.decode.samples);
        let end = rows.and_then(|rows| rows.back()).map(|s| s.at);
        let scale = rows
            .into_iter()
            .flatten()
            .flat_map(|v| [v.video_bitrate_bps, v.audio_bitrate_bps])
            .flatten()
            .fold(1_000.0, f64::max);
        if let (Some(first), Some(last)) = (rows.and_then(|rows| rows.front()), end) {
            let span = last
                .saturating_duration_since(first.at)
                .min(HISTORY_WINDOW)
                .as_secs_f64()
                .max(6.);
            for (stream, ink) in [(0, ACCENT), (1, GOLD)] {
                let mut previous: Option<(i32, i32)> = None;
                for point in rows.into_iter().flatten() {
                    if point.break_before {
                        previous = None;
                    }
                    let bps = if stream == 0 {
                        point.video_bitrate_bps
                    } else {
                        point.audio_bitrate_bps
                    };
                    let Some(bps) = bps else {
                        previous = None;
                        continue;
                    };
                    let col = x + a
                        - 3
                        - (last.saturating_duration_since(point.at).as_secs_f64() / span
                            * f64::from(a - 6))
                        .round() as i32;
                    let row = 311 - (bps.clamp(0., scale) / scale * 86.).round() as i32;
                    if col < x + 2 {
                        continue;
                    }
                    if let Some((old_col, old_row)) = previous {
                        let dx = (col - old_col).max(1);
                        for d in 0..=dx {
                            let y = old_row + (row - old_row) * d / dx;
                            let next = old_row + (row - old_row) * (d + 1).min(dx) / dx;
                            p.fill(
                                (old_col + d).min(x + a - 2),
                                y.min(next),
                                1,
                                (y - next).abs() + 2,
                                ink,
                            );
                        }
                    } else {
                        p.fill(col, row, 2, 2, ink);
                    }
                    previous = Some((col, row));
                }
            }
        } else {
            p.label(
                [x + 8, 240, a - 16, 50],
                "Open media to see current playback estimates.",
                13,
                450,
                MUTED,
                CENTER,
            );
        }
        p.label(
            [x, 317, a, 17],
            "Up to 60 seconds, both on one bitrate scale",
            12,
            400,
            MUTED,
            LEFT,
        );
        metric(
            341,
            "Container / estimated filter rate",
            &format!(
                "{} / {}",
                fps(s.and_then(|v| v.container_fps)),
                fps(s.and_then(|v| v.estimated_vf_fps))
            ),
        );
        metric(
            370,
            "Demux cache ahead",
            &s.and_then(|v| v.demuxer_cache_seconds)
                .map_or_else(|| "Not reported".into(), |v| format!("{v:.1} s")),
        );
        metric(
            399,
            "Dropped: decoder / video output",
            &format!(
                "{} / {}",
                frames(s.and_then(|v| v.decoder_drops)),
                frames(s.and_then(|v| v.output_drops))
            ),
        );
        p.label(
            [x, 424, a, 20],
            "Cache is not decoder depth. Rate is estimated, not an exact VFR trace.",
            12,
            450,
            MUTED,
            LEFT,
        );
    }
    fn paint_decode_badge(&self, p: &Canvas, w: i32, h: i32) {
        let s = self.decode_latest();
        p.fill(0, 0, w + 1, h + 1, 0x121b26);
        p.fill(0, 0, 2, h, ACCENT);
        p.eyebrow([11, 5, w - 22, 18], "Live decode", ACCENT, LEFT);
        p.label(
            [11, 22, w - 22, 19],
            &format!(
                "{}    ·    Video {}",
                active(s),
                bitrate(s.and_then(|v| v.video_bitrate_bps))
            ),
            13,
            550,
            TEXT,
            LEFT,
        );
        let cache = s
            .and_then(|v| v.demuxer_cache_seconds)
            .map_or_else(|| "n/a".into(), |v| format!("{v:.1} s"));
        p.mono(
            [11, 40, w - 22, 18],
            &format!(
                "Cache {cache}   ·   Output drops {}",
                frames(s.and_then(|v| v.output_drops))
            ),
            11,
            MUTED,
            LEFT,
        );
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            buffered(dc, dpi, r, |p| {
                inspect(|app| app.paint_decode_badge(p, dp(r.right, dpi), dp(r.bottom, dpi)));
            });
            EndPaint(hwnd, &paint);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

#[cfg(test)]
mod tests {
    use super::monitor_needed;
    #[test]
    fn retained_overlay_preference_does_not_monitor_without_any_readout() {
        assert!(!monitor_needed(false, false));
        assert!(monitor_needed(true, false));
        assert!(monitor_needed(false, true));
    }
}

#[cfg(test)]
mod decode_ack_tests {
    use super::*;

    #[test]
    fn accepted_session_preference_survives_file_switch_without_a_stale_toast() {
        let mut view = View::default();
        assert!(!view.mode_ack(8, 7, false, true));
        assert_eq!(view.prefer_gpu, Some(false));
        assert!(!view.mode_ack(8, 7, true, false));
        assert_eq!(view.prefer_gpu, Some(false));
        assert!(view.mode_ack(8, 8, true, true));
        assert_eq!(view.prefer_gpu, Some(true));
    }
}

//! App-window-only benchmark observer. No screen capture, IPC to real players,
//! test APIs inside Fio, or rendering shortcuts. Protocol on stdio:
//! "watch PID" then "stop" or "quit". Emits valid marker IDs and compositor QPC.
//! Opt-in "watch-resize PID" also emits "resize WIDTH HEIGHT" after pool recreation.
//! "watch-peer PID fio|vlc|mpc|ffplay|wmp" reads bench/peer_fixtures.py markers.
use std::{
    io::{self, BufRead, Write},
    ptr::null_mut,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            *,
        },
    },
    core::{Interface, Result, factory},
};
use windows_sys::Win32::{
    Foundation::{HWND as RawWindow, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
        WindowsAndMessaging::*,
    },
};

const FRAME_FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const FRAME_BUFFERS: i32 = 4;
const MAX_ROW_WIDTH: u32 = 4096;

fn scanline_box(
    content: SizeInt32,
    texture: (u32, u32),
    left: u32,
    y: u32,
    width: u32,
) -> Option<D3D11_BOX> {
    let right = left.checked_add(width)?;
    let bottom = y.checked_add(1)?;
    let content_width = u32::try_from(content.Width).ok()?;
    let content_height = u32::try_from(content.Height).ok()?;
    (width > 0
        && width <= MAX_ROW_WIDTH
        && right <= content_width.min(texture.0)
        && bottom <= content_height.min(texture.1))
    .then_some(D3D11_BOX {
        left,
        top: y,
        front: 0,
        right,
        bottom,
        back: 1,
    })
}

struct Capture {
    interop: IGraphicsCaptureItemInterop,
    device: IDirect3DDevice,
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
}
fn say(s: &str) {
    let mut out = io::stdout().lock();
    writeln!(out, "{s}").expect("benchmark stdout");
    out.flush().expect("benchmark stdout");
}

pub(super) fn run() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin()
            .lock()
            .lines()
            .map_while(std::result::Result::ok)
        {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let observer = unsafe { Capture::start()? };
    say("ready");
    while let Ok(command) = rx.recv() {
        if command == "quit" {
            break;
        }
        if command == "stop" {
            say("stopped");
            continue;
        }
        if command == "sync" {
            say("synchronized");
            continue;
        }
        let mut words = command.split_ascii_whitespace();
        let verb = words.next();
        let pid = words.next().and_then(|p| p.parse::<u32>().ok());
        let kind = match (verb, words.next(), words.next()) {
            (Some("watch" | "watch-resize"), None, None) => Some(Kind::Fio),
            (Some("watch-peer"), Some("fio"), None) => Some(Kind::PeerFio),
            (Some("watch-peer"), Some("vlc"), None) => Some(Kind::Vlc),
            (Some("watch-peer"), Some("wmp"), None) => Some(Kind::Legacy),
            (Some("watch-peer"), Some("ffplay"), None) => Some(Kind::Ffplay),
            (Some("watch-peer"), Some("mpc"), None) => Some(Kind::Mpc),
            _ => None,
        };
        let Some((pid, kind)) = pid.zip(kind) else {
            say("error invalid command");
            continue;
        };
        match unsafe { observer.watch(pid, kind, &rx, verb == Some("watch-resize")) } {
            Ok(true) => say("stopped"),
            Ok(false) => break,
            Err(e) => say(&format!("error {e}")),
        }
    }
    drop(observer);
    unsafe {
        RoUninitialize();
    }
    Ok(())
}
#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Kind {
    #[default]
    Fio,
    PeerFio,
    Vlc,
    Legacy,
    Ffplay,
    Mpc,
}

#[derive(Default)]
struct Search {
    pid: u32,
    window: RawWindow,
    kind: Kind,
}
unsafe extern "system" fn find(w: RawWindow, ctx: LPARAM) -> windows_sys::core::BOOL {
    let s = unsafe { &mut *(ctx as *mut Search) };
    let mut pid = 0;
    let mut class = [0; 32];
    unsafe { GetWindowThreadProcessId(w, &mut pid) };
    if pid != s.pid {
        return 1;
    }
    let n = unsafe { GetClassNameW(w, class.as_mut_ptr(), 32) }.max(0) as usize;
    let class = String::from_utf16_lossy(&class[..n]);
    if unsafe { IsWindowVisible(w) == 0 || !GetWindow(w, GW_OWNER).is_null() } {
        return 1;
    }
    let expected = match s.kind {
        Kind::Fio | Kind::PeerFio => class == "Fio.Cinema.1",
        Kind::Vlc => {
            class.starts_with("Qt") && {
                let mut caption = [0u16; 160];
                let n = unsafe { GetWindowTextW(w, caption.as_mut_ptr(), 160) }.max(0) as usize;
                String::from_utf16_lossy(&caption[..n]).contains("VLC media player")
            }
        }
        Kind::Legacy => class == "WMPlayerApp" || class == "WMP Skin Host",
        Kind::Ffplay => class == "SDL_app",
        Kind::Mpc => class == "MediaPlayerClassicW",
    };
    if expected {
        let mut r = RECT::default();
        if unsafe { GetClientRect(w, &mut r) } != 0 && r.right > 320 && r.bottom > 200 {
            s.window = w;
            return 0;
        }
    }
    1
}
unsafe fn video_rect(h: RawWindow) -> Option<(u32, u32, u32, u32)> {
    unsafe {
        let mut frame = RECT::default();
        if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS as _,
            (&mut frame as *mut RECT).cast(),
            size_of::<RECT>() as _,
        ) != 0
        {
            return None;
        }
        let mut w = GetWindow(h, GW_CHILD);
        let mut host = RECT::default();
        while !w.is_null() {
            let mut class = [0; 16];
            let n = GetClassNameW(w, class.as_mut_ptr(), 16).max(0) as usize;
            if IsWindowVisible(w) != 0
                && String::from_utf16_lossy(&class[..n]).eq_ignore_ascii_case("Static")
            {
                let mut r = RECT::default();
                if GetWindowRect(w, &mut r) != 0 && (r.right - r.left) > host.right - host.left {
                    host = r;
                }
            }
            w = GetWindow(w, GW_HWNDNEXT);
        }
        let (hw, hh) = (host.right - host.left, host.bottom - host.top);
        if hw <= 64 || hh <= 64 {
            return None;
        }
        let (w, h) = if 9 * hw < 16 * hh {
            (hw, 9 * hw / 16)
        } else {
            (16 * hh / 9, hh)
        };
        let (left, top) = (
            host.left - frame.left + (hw - w) / 2,
            host.top - frame.top + (hh - h) / 2,
        );
        Some((
            left.try_into().ok()?,
            top.try_into().ok()?,
            w as u32,
            h as u32,
        ))
    }
}
impl Capture {
    unsafe fn start() -> Result<Self> {
        unsafe {
            assert!(GraphicsCaptureSession::IsSupported()?);
            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.unwrap();
            let dxgi: IDXGIDevice = device.cast()?;
            let wrapped: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            use windows::Win32::Graphics::Dxgi::Common::{
                DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
            };
            let mut staging = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: MAX_ROW_WIDTH,
                    Height: 1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut staging),
            )?;
            Ok(Self {
                interop,
                device: wrapped,
                context: context.unwrap(),
                staging: staging.unwrap(),
            })
        }
    }
    unsafe fn watch(
        &self,
        pid: u32,
        kind: Kind,
        rx: &Receiver<String>,
        report_resize: bool,
    ) -> Result<bool> {
        unsafe {
            let deadline = Instant::now() + Duration::from_secs(6);
            let h = loop {
                let mut s = Search {
                    pid,
                    window: null_mut(),
                    kind,
                };
                EnumWindows(Some(find), (&mut s as *mut Search) as _);
                if !s.window.is_null() {
                    break s.window;
                }
                if let Ok(cmd) = rx.try_recv() {
                    return Ok(cmd != "quit");
                }
                if Instant::now() >= deadline {
                    say("error no matching player window");
                    return Ok(true);
                }
                thread::sleep(Duration::from_millis(1));
            };
            let item: GraphicsCaptureItem = self.interop.CreateForWindow(HWND(h as _))?;
            let mut pool_size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &self.device,
                FRAME_FORMAT,
                FRAME_BUFFERS,
                pool_size,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);
            session.StartCapture()?;
            say("watching");
            let mut prior = None;
            let result = (|| -> Result<bool> {
                loop {
                    match rx.try_recv() {
                        Ok(cmd) => return Ok(cmd != "quit"),
                        Err(mpsc::TryRecvError::Disconnected) => return Ok(false),
                        _ => {}
                    }
                    if let Ok(frame) = pool.TryGetNextFrame() {
                        let size = frame.ContentSize()?;
                        if size.Width <= 0 || size.Height <= 0 {
                            frame.Close()?;
                            continue;
                        }
                        if (size.Width, size.Height) != (pool_size.Width, pool_size.Height) {
                            // ContentSize can announce the new size before the
                            // frame's backing texture grows. Don't sample this
                            // frame, and release it before recreating the pool.
                            frame.Close()?;
                            drop(frame);
                            pool.Recreate(&self.device, FRAME_FORMAT, FRAME_BUFFERS, size)?;
                            pool_size = size;
                            if report_resize {
                                say(&format!("resize {} {}", size.Width, size.Height));
                            }
                            continue;
                        }
                        let marker = if kind == Kind::Fio {
                            match video_rect(h) {
                                Some(rect) => self.marker(&frame, size, rect),
                                None => Ok(None),
                            }
                        } else {
                            self.peer_marker(&frame, size)
                        };
                        // Close the checked-out frame even if the GPU read failed.
                        let packet = marker.and_then(|result| {
                            let Some(key) = result.filter(|&key| Some(key) != prior) else {
                                return Ok(None);
                            };
                            frame.SystemRelativeTime().map(|t| Some((key, t.Duration)))
                        });
                        frame.Close()?;
                        if let Some(((token, id), qpc)) = packet? {
                            prior = Some((token, id));
                            say(&format!("frame {qpc} {token} {id}"));
                        }
                    } else {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
            })();
            let close_session = session.Close();
            let close_pool = pool.Close();
            let keep = result?;
            close_session?;
            close_pool?;
            Ok(keep)
        }
    }

    unsafe fn with_row<T>(
        &self,
        frame: &Direct3D11CaptureFrame,
        content: SizeInt32,
        left: u32,
        y: u32,
        width: u32,
        decode: impl FnOnce(&[u8]) -> T,
    ) -> Result<Option<T>> {
        unsafe {
            let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let tex: ID3D11Texture2D = surface.GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            let Some(bounds) = scanline_box(content, (desc.Width, desc.Height), left, y, width)
            else {
                return Ok(None);
            };
            self.context
                .CopySubresourceRegion(&self.staging, 0, 0, 0, 0, &tex, 0, Some(&bounds));
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let bytes = width as usize * 4;
            let value = if map.pData.is_null() || (map.RowPitch as usize) < bytes {
                None
            } else {
                Some(decode(std::slice::from_raw_parts(
                    map.pData.cast::<u8>(),
                    bytes,
                )))
            };
            self.context.Unmap(&self.staging, 0);
            Ok(value)
        }
    }

    fn marker(
        &self,
        frame: &Direct3D11CaptureFrame,
        size: SizeInt32,
        (left, top, width, height): (u32, u32, u32, u32),
    ) -> Result<Option<(u32, u32)>> {
        let Some(y) = height
            .checked_mul(311)
            .and_then(|h| top.checked_add(h / 360))
        else {
            return Ok(None);
        };
        unsafe {
            self.with_row(frame, size, left, y, width, |row| {
                // 16 tiles: 10-bit display ID, two-bit clip ID, four-bit pilot.
                let mut code = 0;
                let mut valid = true;
                for i in 0..16 {
                    let x = (36 + 37 * i) * width / 640;
                    let p = &row[x as usize * 4..][..3];
                    let y =
                        (29 * u32::from(p[0]) + 150 * u32::from(p[1]) + 77 * u32::from(p[2])) >> 8;
                    if y > 190 {
                        code |= 1 << i;
                    } else if y > 72 {
                        valid = false;
                    }
                }
                (valid && code >> 12 == 0b1101).then_some(((code >> 10) & 3, code & 1023))
            })
        }
        .map(Option::flatten)
    }

    fn peer_marker(
        &self,
        frame: &Direct3D11CaptureFrame,
        size: SizeInt32,
    ) -> Result<Option<(u32, u32)>> {
        if !(320..=MAX_ROW_WIDTH as i32).contains(&size.Width) || size.Height < 240 {
            return Ok(None);
        }
        let level = unsafe {
            self.with_row(
                frame,
                size,
                0,
                size.Height as u32 / 2,
                size.Width as u32,
                |row| {
                    row.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| {
                            let l = (29 * u32::from(p[0])
                                + 150 * u32::from(p[1])
                                + 77 * u32::from(p[2]))
                                >> 8;
                            if l > 175 {
                                1_i8
                            } else if l < 60 {
                                0_i8
                            } else {
                                -1_i8
                            }
                        })
                        .collect::<Vec<_>>()
                },
            )
        }?;
        Ok(level.as_deref().and_then(decode_peer))
    }
}

// Maps a marker copied from one centered DWM scanline. Axis estimates are
// searched without asking the player where it drew the picture. A pilot,
// redundant CRC and several adjacent scale estimates protect against decoding
// a menu, poster, splash or different chapter as a correct frame.
fn decode_peer(row: &[i8]) -> Option<(u32, u32)> {
    let outer = row.len();
    let mut best = (0_u32, 0_u32);
    let mut hits = [(0u32, 0_u32); 8];
    for w in ((outer * 55 / 100)..=outer).rev().step_by(5) {
        for shift in [0_i32, -4, 4, -8, 8, -12, 12, -18, 18, -24, 24, -32, 32] {
            let start = (outer as i32 - w as i32) / 2 + shift;
            if start < 0 || start as usize + w > outer {
                continue;
            }
            let mut code = 0;
            let mut valid = true;
            for bit in 0..24 {
                let x = start as usize + (32 + 25 * bit) * w / 640;
                let v = row[x];
                if v < 0 || (bit < 7 && v as u32 != (0b1011011 >> bit) & 1) {
                    valid = false;
                    break;
                }
                code |= (v as u32) << bit;
            }
            if !valid {
                continue;
            }
            let token = (code >> 7) & 3;
            let idx = (code >> 9) & 1023;
            let crc = (code >> 19) & 31;
            if !(1..=3).contains(&token)
                || idx >= 360
                || crc != ((idx * 13) ^ (idx >> 3) ^ (token * 17)) & 31
            {
                continue;
            }
            if let Some(item) = hits.iter_mut().find(|v| v.0 == code || v.1 == 0) {
                if item.1 == 0 {
                    item.0 = code;
                }
                item.1 += 1;
                if item.1 > best.1 {
                    best = *item;
                }
            }
        }
    }
    (best.1 >= 2).then_some(((best.0 >> 7) & 3, (best.0 >> 9) & 1023))
}

#[cfg(test)]
mod peer_tests {
    use super::*;

    #[test]
    fn centered_peer_scanline_verifies_pilot_and_payload() {
        let token = 2u32;
        let id = 160u32;
        let word =
            0b1011011 | token << 7 | id << 9 | (((id * 13) ^ (id >> 3) ^ (token * 17)) & 31) << 19;
        let data: Vec<_> = (0..1138)
            .map(|i| {
                if !(61..1081).contains(&i) {
                    return -1;
                }
                let t = (i - 61) * 640 / 1020;
                if !(21..621).contains(&t) {
                    return -1;
                }
                let x = t - 21;
                if x % 25 >= 22 {
                    -1
                } else {
                    ((word >> (x / 25)) & 1) as i8
                }
            })
            .collect();
        assert_eq!(decode_peer(&data), Some((token, id)));
        assert_eq!(decode_peer(&vec![1; 1138]), None);
    }
}

#[cfg(test)]
mod geometry_tests {
    use super::*;

    #[test]
    fn refuses_content_outside_backing_texture_or_staging_line() {
        let large = SizeInt32 {
            Width: 3440,
            Height: 1440,
        };
        let small = SizeInt32 {
            Width: 1164,
            Height: 736,
        };
        assert!(scanline_box(large, (1164, 736), 440, 1244, 2560).is_none());
        assert!(scanline_box(large, (1164, 1440), 440, 715, 2560).is_none());
        assert!(scanline_box(small, (3440, 1440), 0, 736, 1000).is_none());
        assert!(scanline_box(small, (3440, 1440), 2, 100, 1164).is_none());
        assert!(scanline_box(large, (3440, 1440), u32::MAX, 1, 2).is_none());
        assert!(scanline_box(large, (3440, 1440), 0, u32::MAX, 2).is_none());
        assert!(scanline_box(large, (3440, 1440), 0, 0, 0).is_none());
        assert!(
            scanline_box(
                SizeInt32 {
                    Width: -1,
                    Height: 1440
                },
                (3440, 1440),
                0,
                0,
                1
            )
            .is_none()
        );
        assert!(
            scanline_box(
                SizeInt32 {
                    Width: 8000,
                    Height: 1440
                },
                (8000, 1440),
                0,
                0,
                MAX_ROW_WIDTH + 1
            )
            .is_none()
        );
        let edge = scanline_box(large, (3440, 1440), 1000, 1439, 2440).unwrap();
        assert_eq!(
            (edge.left, edge.top, edge.right, edge.bottom),
            (1000, 1439, 3440, 1440)
        );
    }
}

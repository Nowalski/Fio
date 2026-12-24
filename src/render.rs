//! Experimental app-owned SDR surface. All immediate-context work happens here.
//! mpv wakes this thread; the UI and playback command queues never wait for a draw.
use crate::mpv::{Api, Handle, Param};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle, Thread},
};
use windows::{
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{BOOL, Interface},
};

enum Operation {
    Resize(u32, u32),
    Grab(PathBuf),
    ArmStep,
    Stop,
}

/// During --proof a paused time-pos change may precede the next render
/// callback. Retain a pending grab until that callback, in either order.
#[derive(Default)]
struct Probe {
    waiting: bool,
    grab: Option<PathBuf>,
}
impl Probe {
    fn ready(&mut self, updated: bool) -> Option<PathBuf> {
        if updated {
            self.waiting = false;
        }
        if self.waiting { None } else { self.grab.take() }
    }
}

#[test]
fn step_capture_needs_a_new_render_update_in_either_order() {
    for early in [true, false] {
        let mut probe = Probe {
            waiting: true,
            ..Default::default()
        };
        assert!(probe.ready(early).is_none());
        probe.grab = Some("step.bmp".into());
        if !early {
            assert!(probe.ready(false).is_none());
        }
        assert_eq!(probe.ready(!early).as_deref(), Some(Path::new("step.bmp")));
        assert!(probe.ready(true).is_none());
    }
}
pub struct Presenter {
    tx: mpsc::Sender<Operation>,
    join: Option<JoinHandle<()>>,
}
unsafe extern "C" fn signal(user: *mut c_void) {
    if !user.is_null() {
        unsafe { &*user.cast::<Thread>() }.unpark();
    }
}
pub enum Feedback {
    Ready(String),
    StepArmed,
    Error(String),
    Grabbed(PathBuf),
}
impl Presenter {
    pub fn start(
        api: Arc<Api>,
        ctx: usize,
        win: usize,
        width: u32,
        height: u32,
        feedback: impl Fn(Feedback) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let join = thread::spawn(move || {
            // Window, mpv handle and API all outlive the owner. No normal mpv_* command is
            // ever made here; only mpv_render_* functions may touch the handle.
            match unsafe {
                Surface::new(
                    api,
                    ctx as Handle,
                    HWND(win as _),
                    width.max(1),
                    height.max(1),
                )
            } {
                Ok(s) => {
                    feedback(Feedback::Ready(s.adapter.clone()));
                    let mut probe = Probe::default();
                    loop {
                        let mut resize = None;
                        let mut arm = false;
                        while let Ok(op) = rx.try_recv() {
                            match op {
                                Operation::Resize(w, h) => resize = Some((w, h)),
                                Operation::Grab(p) => probe.grab = Some(p),
                                Operation::ArmStep => arm = true,
                                Operation::Stop => return,
                            }
                        }
                        let result = (|| -> Result<(), String> {
                            if let Some((w, h)) = resize {
                                unsafe { s.resize(w, h) }?
                            }
                            let update = unsafe { (s.api.mpv_render_context_update)(s.renderer) };
                            let dest = probe.ready(update & 1 != 0);
                            if update & 1 != 0 || resize.is_some() || dest.is_some() {
                                unsafe { s.draw(dest.as_deref()) }?;
                                if let Some(p) = dest {
                                    feedback(Feedback::Grabbed(p));
                                }
                            }
                            // Drain older updates before the engine issues frame-step.
                            if arm {
                                probe.waiting = true;
                                feedback(Feedback::StepArmed);
                            }
                            Ok(())
                        })();
                        if let Err(e) = result {
                            feedback(Feedback::Error(e));
                            return;
                        }
                        thread::park();
                    }
                }
                Err(e) => feedback(Feedback::Error(e)),
            }
        });
        Self {
            tx,
            join: Some(join),
        }
    }
    fn send(&self, op: Operation) {
        if self.tx.send(op).is_ok()
            && let Some(j) = &self.join
        {
            j.thread().unpark();
        }
    }
    pub fn resize(&self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            self.send(Operation::Resize(w, h));
        }
    }
    pub fn grab(&self, path: PathBuf) {
        self.send(Operation::Grab(path));
    }
    pub fn arm_proof_step(&self) {
        self.send(Operation::ArmStep);
    }
}
impl Drop for Presenter {
    fn drop(&mut self) {
        self.send(Operation::Stop);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}
struct Surface {
    api: Arc<Api>,
    renderer: Handle,
    _wakeup: Box<Thread>,
    device: ID3D11Device,
    immediate: ID3D11DeviceContext,
    swap: IDXGISwapChain,
    adapter: String,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            (self.api.mpv_render_context_set_update_callback)(self.renderer, None, ptr::null_mut());
            (self.api.mpv_render_context_free)(self.renderer);
        }
    }
}
fn failure(e: windows::core::Error) -> String {
    format!("Direct3D 11: {e}")
}
impl Surface {
    unsafe fn new(api: Arc<Api>, ctx: Handle, hwnd: HWND, w: u32, h: u32) -> Result<Self, String> {
        unsafe {
            let (mut device, mut context, mut swap) = (None, None, None);
            let info = DXGI_SWAP_CHAIN_DESC {
                BufferDesc: DXGI_MODE_DESC {
                    Width: w,
                    Height: h,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    ..Default::default()
                },
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                OutputWindow: hwnd,
                Windowed: BOOL(1),
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: 0,
            };
            D3D11CreateDeviceAndSwapChain(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&info),
                Some(&mut swap),
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(failure)?;
            let device = device.ok_or("Missing D3D11 device")?;
            let immediate = context.ok_or("Missing D3D11 context")?;
            let swap = swap.ok_or("Missing DXGI swap chain")?;
            let adapter = device
                .cast::<IDXGIDevice>()
                .and_then(|d| d.GetAdapter())
                .and_then(|a| a.GetDesc())
                .map(|d| {
                    String::from_utf16_lossy(&d.Description)
                        .trim_end_matches('\0')
                        .to_owned()
                })
                .unwrap_or_else(|_| "D3D11".into());
            if let Ok(f) = swap.GetParent::<IDXGIFactory>() {
                let _ = f.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            }
            let mut init = device.as_raw();
            let mut params = [
                Param {
                    kind: 1,
                    data: c"d3d11".as_ptr().cast_mut().cast(),
                },
                Param {
                    kind: 21,
                    data: ptr::from_mut(&mut init).cast(),
                },
                Param {
                    kind: 0,
                    data: ptr::null_mut(),
                },
            ];
            let mut renderer = ptr::null_mut();
            api.check((api.mpv_render_context_create)(
                &mut renderer,
                ctx,
                params.as_mut_ptr(),
            ))?;
            let mut wake = Box::new(thread::current());
            (api.mpv_render_context_set_update_callback)(
                renderer,
                Some(signal),
                ptr::from_mut(&mut *wake).cast(),
            );
            Ok(Self {
                api,
                renderer,
                _wakeup: wake,
                device,
                immediate,
                swap,
                adapter,
            })
        }
    }
    unsafe fn resize(&self, w: u32, h: u32) -> Result<(), String> {
        unsafe {
            self.immediate.ClearState();
            self.swap
                .ResizeBuffers(
                    0,
                    w.max(1),
                    h.max(1),
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
                .map_err(failure)
        }
    }
    unsafe fn draw(&self, grab: Option<&Path>) -> Result<(), String> {
        unsafe {
            let texture: ID3D11Texture2D = self.swap.GetBuffer(0).map_err(failure)?;
            let mut tex = texture.as_raw();
            let mut args = [
                Param {
                    kind: 22,
                    data: ptr::from_mut(&mut tex).cast(),
                },
                Param {
                    kind: 0,
                    data: ptr::null_mut(),
                },
            ];
            self.immediate.ClearState();
            self.api.check((self.api.mpv_render_context_render)(
                self.renderer,
                args.as_mut_ptr(),
            ))?;
            // Staging is activated solely by the explicit private QA capture flag.
            if let Some(p) = grab {
                self.capture(&texture, p)?;
            }
            self.swap
                .Present(1, DXGI_PRESENT(0))
                .ok()
                .map_err(failure)?;
            (self.api.mpv_render_context_report_swap)(self.renderer);
            Ok(())
        }
    }
    unsafe fn capture(&self, src: &ID3D11Texture2D, p: &Path) -> Result<(), String> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            src.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(failure)?;
            let staging = staging.ok_or("GPU readback unavailable")?;
            self.immediate.CopyResource(&staging, src);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.immediate
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .map_err(failure)?;
            let row = desc.Width as usize * 4;
            let bytes = row * desc.Height as usize;
            let mut bmp = vec![0u8; 54 + bytes];
            bmp[..2].copy_from_slice(b"BM");
            for (offset, value) in [
                (2, 54 + bytes as u32),
                (10, 54),
                (14, 40),
                (18, desc.Width),
                (22, desc.Height),
                (26, 0x200001),
                (34, bytes as u32),
            ] {
                bmp[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
            for y in 0..desc.Height as usize {
                let first = 54 + row * (desc.Height as usize - 1 - y);
                let line = std::slice::from_raw_parts(
                    map.pData.cast::<u8>().add(y * map.RowPitch as usize),
                    row,
                );
                bmp[first..first + row].copy_from_slice(line);
            }
            self.immediate.Unmap(&staging, 0);
            std::fs::write(p, bmp).map_err(|e| e.to_string())
        }
    }
}

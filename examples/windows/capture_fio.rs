//! Developer-only DWM capture. No screen/monitor capture. Accepts only
//! the exact Fio window, tool or popup created by the harness (class + PID).
use std::{
    io::Write,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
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
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId};
pub(super) fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let h = args[1].parse::<usize>().unwrap();
    let pid = args[2].parse::<u32>().unwrap();
    let mut actual = 0u32;
    let mut class = [0u16; 64];
    unsafe {
        GetWindowThreadProcessId(h as _, &mut actual);
        assert_eq!(actual, pid);
        let n = GetClassNameW(h as _, class.as_mut_ptr(), 64);
        assert_eq!(
            String::from_utf16_lossy(&class[..n as usize]),
            match args.get(3).map(String::as_str) {
                Some("menu") => "#32768",
                Some("tool") => "Fio.Tools.1",
                Some("preview") => "Fio.TimelinePreview.1",
                Some("decode") => "Fio.DecodeOverlay.1",
                _ => "Fio.Cinema.1",
            }
        );
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let result = capture(HWND(h as _));
        RoUninitialize();
        result
    }
}
fn capture(h: HWND) -> Result<()> {
    unsafe {
        assert!(GraphicsCaptureSession::IsSupported()?);
        let interop: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, _>()?;
        let item: GraphicsCaptureItem = interop.CreateForWindow(h)?;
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
        let context = context.unwrap();
        let dxgi: IDXGIDevice = device.cast()?;
        let dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &dev,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            item.Size()?,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        session.StartCapture()?;
        let now = Instant::now();
        let frame = loop {
            if let Ok(f) = pool.TryGetNextFrame() {
                break f;
            }
            assert!(
                now.elapsed() < Duration::from_secs(3),
                "No compositor frame received."
            );
            thread::sleep(Duration::from_millis(3));
        };
        let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let tex: ID3D11Texture2D = surface.GetInterface()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        context.CopyResource(&staging, &tex);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let row = desc.Width as usize * 4;
        let mut output = Vec::with_capacity(8 + row * desc.Height as usize);
        output.extend_from_slice(&desc.Width.to_le_bytes());
        output.extend_from_slice(&desc.Height.to_le_bytes());
        for y in 0..desc.Height as usize {
            output.extend_from_slice(std::slice::from_raw_parts(
                map.pData.cast::<u8>().add(y * map.RowPitch as usize),
                row,
            ));
        }
        context.Unmap(&staging, 0);
        frame.Close()?;
        session.Close()?;
        pool.Close()?;
        std::io::stdout().write_all(&output).unwrap();
        Ok(())
    }
}

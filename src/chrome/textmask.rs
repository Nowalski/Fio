//! Use the system font for shaping and fallback. Antialiased GDI alone can
//! return thresholded stems at 100% scaling. Rasterize a neutral coverage mask,
//! not coloured subpixels; composite only this text rectangle at display size.
use super::*;

pub(super) struct Run<'a> {
    pub rect: RECT,
    pub text: &'a [u16],
    pub size: i32,
    pub weight: i32,
    pub color: u32,
    pub flags: u32,
    pub face: &'a str,
}

impl Run<'_> {
    pub(super) fn draw(&self, canvas: &Canvas) -> bool {
        let left = self.rect.left;
        let top = self.rect.top;
        let width = self.rect.right - left;
        let height = self.rect.bottom - top;
        let k = if canvas.dpi <= 120 { 3 } else { 2 };
        let (w, h) = (width * k, height * k);
        if width < 1 || height < 1 || i64::from(w) * i64::from(h) > 4_194_304 {
            return false;
        }
        unsafe {
            if RectVisible(canvas.dc, &self.rect) == 0 {
                return true;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let dc = CreateCompatibleDC(canvas.dc);
            if dc.is_null() {
                return false;
            }
            let mut bits = null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if dib.is_null() || bits.is_null() {
                if !dib.is_null() {
                    DeleteObject(dib);
                }
                DeleteDC(dc);
                return false;
            }
            let oldbitmap = SelectObject(dc, dib);
            let f = font(self.face, self.size, self.weight, canvas.dpi * k);
            let oldfont = SelectObject(dc, f);
            let mut r = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            PatBlt(dc, 0, 0, w, h, BLACKNESS);
            SetTextColor(dc, 0xffffff);
            SetBkMode(dc, TRANSPARENT as i32);
            DrawTextW(dc, self.text.as_ptr(), -1, &mut r, self.flags);
            // GDI may batch its work. Flush before touching the DIB's CPU bytes.
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize);
            // Resolve towards the upper-left, into already-consumed texels.
            let area = (k * k) as u32;
            for y in 0..height {
                for x in 0..width {
                    let mut sum = 0;
                    for row in 0..k {
                        let base = ((y * k + row) * w + x * k) as usize;
                        for p in &pixels[base..base + k as usize] {
                            sum += (p >> 8) & 255;
                        }
                    }
                    let a = (sum + area / 2) / area;
                    let channel = |shift: u32| (((self.color >> shift) & 255) * a + 127) / 255;
                    pixels[(y * w + x) as usize] =
                        (a << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
                }
            }
            let ok = GdiAlphaBlend(
                canvas.dc,
                left,
                top,
                width,
                height,
                dc,
                0,
                0,
                width,
                height,
                BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                },
            );
            SelectObject(dc, oldfont);
            DeleteObject(f);
            SelectObject(dc, oldbitmap);
            DeleteObject(dib);
            DeleteDC(dc);
            ok != 0
        }
    }
}

//! Reviewable black-bar measurement from one decoded frame. This only proposes
//! a renderer crop for the shell to show the user; it never edits media.
//! Every rounding step keeps picture rather than cutting into it.

pub const MAX_PIXELS: usize = 8192 * 8192;
/// Full-range luma at or below this value counts as a bar pixel.
const DARK: u32 = 28;
/// A bar line may contain a little compression noise (per mille of samples).
const NOISE_PER_MILLE: u32 = 8;
/// The first picture line beside a bar must be clearly lit (percent).
const EDGE_LIT_PERCENT: u32 = 4;
/// Each bar may cover at most this share of the frame (percent).
const MAX_BAR_PERCENT: usize = 30;
/// Opposite bars may differ by this share of the frame and still be kept.
const SYMMETRY_PERCENT: usize = 2;

/// Per-line counts of lit pixels in a BGR0 frame, in grab orientation.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub width: usize,
    pub height: usize,
    rows: Vec<u32>,
    cols: Vec<u32>,
    row_samples: u32,
    col_samples: u32,
}

impl Profile {
    /// `data` is `height` rows of `stride` bytes in B, G, R, X order.
    pub fn measure(data: &[u8], width: usize, height: usize, stride: usize) -> Option<Self> {
        if width < 16
            || height < 16
            || width.checked_mul(height)? > MAX_PIXELS
            || stride < width.checked_mul(4)?
            || data.len() < stride.checked_mul(height - 1)?.checked_add(width * 4)?
        {
            return None;
        }
        let lit = |px: &[u8; 4]| {
            (u32::from(px[2]) * 54 + u32::from(px[1]) * 183 + u32::from(px[0]) * 19) >> 8 > DARK
        };
        // Every row and every column is classified, from a bounded sample
        // of the other axis. A 4K frame reads about four million pixels.
        let sx = (width / 960).max(1);
        let sy = (height / 540).max(1);
        let mut rows = vec![0u32; height];
        let mut cols = vec![0u32; width];
        for (y, count) in rows.iter_mut().enumerate() {
            let line = data[y * stride..y * stride + width * 4].as_chunks::<4>().0;
            *count = line.iter().step_by(sx).filter(|px| lit(px)).count() as u32;
            if y % sy == 0 {
                for (column, px) in cols.iter_mut().zip(line) {
                    *column += u32::from(lit(px));
                }
            }
        }
        Some(Self {
            width,
            height,
            rows,
            cols,
            row_samples: width.div_ceil(sx) as u32,
            col_samples: height.div_ceil(sy) as u32,
        })
    }
}

/// Bar thickness on each side, in grab pixels.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Insets {
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
    pub left: usize,
}

fn bars(lines: &[u32], samples: u32) -> Result<(usize, usize), &'static str> {
    let bar = |n: u32| n * 1000 <= samples * NOISE_PER_MILLE;
    let lead = lines.iter().take_while(|&&n| bar(n)).count();
    if lead == lines.len() {
        return Err("This frame is too dark to measure. Try again on a brighter scene.");
    }
    let tail = lines.iter().rev().take_while(|&&n| bar(n)).count();
    let span = lines.len();
    let edge_lit = |n: u32| n * 100 >= samples * EDGE_LIT_PERCENT;
    if (lead > 0 && !edge_lit(lines[lead])) || (tail > 0 && !edge_lit(lines[span - 1 - tail])) {
        return Err("The picture edges are too dark to measure. Try a brighter scene.");
    }
    if (lead.max(tail)) * 100 > span * MAX_BAR_PERCENT {
        return Err("The dark area is too large to be a letterbox. Try another scene.");
    }
    // A few pixels of edge noise are not letterboxing.
    let tiny = (span / 200).max(2);
    let (mut lead, mut tail) = (
        if lead < tiny { 0 } else { lead },
        if tail < tiny { 0 } else { tail },
    );
    // Real letterboxing is balanced. A one-sided dark band is more likely a
    // dark part of the picture, so keep only what both sides agree on.
    if lead.abs_diff(tail) * 100 > span * SYMMETRY_PERCENT {
        let shared = lead.min(tail);
        lead = shared;
        tail = shared;
    }
    Ok((lead, tail))
}

impl Profile {
    pub fn detect(&self) -> Result<Insets, &'static str> {
        let (top, bottom) = bars(&self.rows, self.row_samples)?;
        let (left, right) = bars(&self.cols, self.col_samples)?;
        Ok(Insets {
            top,
            right,
            bottom,
            left,
        })
    }
}

/// A crop rectangle in decoded source pixels, as mpv's `video-crop` expects.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Crop {
    pub fn mpv(self) -> String {
        format!("{}x{}+{}+{}", self.w, self.h, self.x, self.y)
    }
    /// The smallest rectangle containing both crops: repeated detections
    /// can only keep more picture, never remove more.
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (self.x + self.w).max(other.x + other.w);
        let bottom = (self.y + self.h).max(other.y + other.h);
        Self {
            x,
            y,
            w: right - x,
            h: bottom - y,
        }
    }
    pub fn fits(self, width: u32, height: u32) -> bool {
        self.w >= 16
            && self.h >= 16
            && self.x.checked_add(self.w).is_some_and(|r| r <= width)
            && self.y.checked_add(self.h).is_some_and(|b| b <= height)
    }
}

/// What the renderer reported alongside the measured frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub source_w: u32,
    pub source_h: u32,
    pub display_w: u32,
    pub display_h: u32,
    /// Total clockwise rotation (container plus user), in degrees.
    pub rotation: i64,
}

/// One measured frame and the geometry reported with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub profile: Profile,
    pub geometry: Geometry,
}

impl Measured {
    /// `Ok(None)` means the frame was measured and has no bars to remove.
    pub fn crop(&self) -> Result<Option<Crop>, &'static str> {
        let insets = self.profile.detect()?;
        if insets == Insets::default() {
            return Ok(None);
        }
        Ok(source_crop(
            insets,
            self.profile.width,
            self.profile.height,
            self.geometry,
        ))
    }
}

/// Map grab insets to source pixels. Insets are scaled by fraction
/// (anamorphic grabs may be resized) and rounded down to even values so
/// chroma stays aligned and no picture is lost.
///
/// Rotated pictures are refused: mpv 0.42 validates `video-crop` against
/// the source frame when the renderer rotates, but against the rotated
/// frame when rotation happens in the filter chain, so one rectangle can't
/// be correct for every output path.
pub fn source_crop(insets: Insets, grab_w: usize, grab_h: usize, g: Geometry) -> Option<Crop> {
    if grab_w == 0
        || grab_h == 0
        || g.source_w < 16
        || g.source_h < 16
        || g.rotation.rem_euclid(360) != 0
    {
        return None;
    }
    let horizontal = |n: usize| n as f64 / grab_w as f64;
    let vertical = |n: usize| n as f64 / grab_h as f64;
    let (left, top, right, bottom) = (
        horizontal(insets.left),
        vertical(insets.top),
        horizontal(insets.right),
        vertical(insets.bottom),
    );
    let even = |fraction: f64, span: u32| ((fraction * f64::from(span)).floor() as u32) & !1;
    let (x, y) = (even(left, g.source_w), even(top, g.source_h));
    let w = g
        .source_w
        .checked_sub(x)?
        .checked_sub(even(right, g.source_w))?;
    let h = g
        .source_h
        .checked_sub(y)?
        .checked_sub(even(bottom, g.source_h))?;
    let crop = Crop { x, y, w, h };
    crop.fits(g.source_w, g.source_h).then_some(crop)
}

/// Displayed aspect of the cropped (unrotated) picture.
pub fn displayed_ratio(crop: Crop, g: Geometry) -> Option<f64> {
    if g.source_w == 0 || g.source_h == 0 || g.display_w == 0 || g.display_h == 0 || crop.h == 0 {
        return None;
    }
    let w = f64::from(crop.w) * f64::from(g.display_w) / f64::from(g.source_w);
    let h = f64::from(crop.h) * f64::from(g.display_h) / f64::from(g.source_h);
    (w / h).is_finite().then_some(w / h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic BGR0 frame: a textured picture inside black bars.
    fn frame(w: usize, h: usize, stride: usize, picture: (usize, usize, usize, usize)) -> Vec<u8> {
        let (x0, y0, x1, y1) = picture;
        let mut data = vec![0u8; stride * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * stride + x * 4;
                if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                    let v = 60 + ((x * 7 + y * 3) % 150) as u8;
                    data[i..i + 3].copy_from_slice(&[v, v / 2 + 40, 255 - v]);
                } else {
                    // Faint encoder noise inside the bars.
                    data[i] = if (x + y) % 97 == 0 { 40 } else { 3 };
                }
            }
        }
        data
    }

    fn geometry(w: u32, h: u32, rotation: i64) -> Geometry {
        Geometry {
            source_w: w,
            source_h: h,
            display_w: w,
            display_h: h,
            rotation,
        }
    }

    #[test]
    fn finds_symmetric_letterbox_and_pillarbox() {
        let data = frame(320, 240, 1280, (0, 30, 320, 210));
        let p = Profile::measure(&data, 320, 240, 1280).unwrap();
        let insets = p.detect().unwrap();
        assert_eq!(
            insets,
            Insets {
                top: 30,
                bottom: 30,
                left: 0,
                right: 0
            }
        );
        let crop = source_crop(insets, 320, 240, geometry(320, 240, 0)).unwrap();
        assert_eq!(crop.mpv(), "320x180+0+30");
        let ratio = displayed_ratio(crop, geometry(320, 240, 0)).unwrap();
        assert!((ratio - 16. / 9.).abs() < 0.01);

        let data = frame(400, 200, 1664, (50, 0, 350, 200));
        let p = Profile::measure(&data, 400, 200, 1664).unwrap();
        assert_eq!(
            source_crop(p.detect().unwrap(), 400, 200, geometry(400, 200, 0)),
            Some(Crop {
                x: 50,
                y: 0,
                w: 300,
                h: 200
            })
        );
    }

    #[test]
    fn rotated_pictures_are_never_given_a_crop() {
        // A 90° grab (240×320) of a 320×240 source shows its bars at the
        // sides. The crop space differs by renderer, so it is refused.
        let data = frame(240, 320, 960, (30, 0, 210, 320));
        let p = Profile::measure(&data, 240, 320, 960).unwrap();
        let insets = p.detect().unwrap();
        assert_eq!((insets.left, insets.right), (30, 30));
        for rotation in [90, 180, 270, -90, 45] {
            assert!(source_crop(insets, 240, 320, geometry(320, 240, rotation)).is_none());
        }
        let edges = Insets {
            top: 10,
            right: 20,
            bottom: 30,
            left: 40,
        };
        let c = source_crop(edges, 200, 200, geometry(200, 200, 360)).unwrap();
        assert_eq!((c.x, c.y, c.w, c.h), (40, 10, 140, 160));
    }

    #[test]
    fn dark_frames_and_dark_edges_are_refused_not_cropped() {
        let black = vec![0u8; 320 * 4 * 240];
        let p = Profile::measure(&black, 320, 240, 1280).unwrap();
        assert!(p.detect().is_err());
        // A barely lit picture edge next to the bar (a dark scene) is not
        // trusted: 2.5% lit is too much for a bar but too little for picture.
        let mut data = frame(320, 240, 1280, (0, 30, 320, 210));
        for x in 0..320 {
            let i = 30 * 1280 + x * 4;
            let v = if x % 40 == 0 { 200 } else { 4 };
            data[i..i + 3].copy_from_slice(&[v, v, v]);
        }
        let p = Profile::measure(&data, 320, 240, 1280).unwrap();
        assert!(p.detect().is_err());
    }

    #[test]
    fn one_sided_or_oversized_dark_bands_keep_the_picture() {
        // A dark sky at the top only: no crop on that axis.
        let data = frame(320, 240, 1280, (0, 40, 320, 240));
        let p = Profile::measure(&data, 320, 240, 1280).unwrap();
        assert_eq!(p.detect().unwrap(), Insets::default());
        // Bars over 30% per side are refused.
        let data = frame(320, 240, 1280, (0, 80, 320, 160));
        let p = Profile::measure(&data, 320, 240, 1280).unwrap();
        assert!(p.detect().is_err());
        // One-pixel edges are noise, not a letterbox.
        let data = frame(320, 240, 1280, (1, 1, 319, 239));
        let p = Profile::measure(&data, 320, 240, 1280).unwrap();
        assert_eq!(p.detect().unwrap(), Insets::default());
    }

    #[test]
    fn rounding_keeps_picture_and_union_never_shrinks() {
        let odd = Insets {
            top: 31,
            right: 0,
            bottom: 29,
            left: 0,
        };
        let c = source_crop(odd, 320, 240, geometry(320, 240, 0)).unwrap();
        assert_eq!((c.y, c.h), (30, 182));
        // A half-size anamorphic grab maps by fraction.
        let half = Insets {
            top: 15,
            right: 0,
            bottom: 15,
            left: 0,
        };
        assert_eq!(
            source_crop(half, 160, 120, geometry(320, 240, 0))
                .unwrap()
                .mpv(),
            "320x180+0+30"
        );
        let a = Crop {
            x: 0,
            y: 30,
            w: 320,
            h: 180,
        };
        let b = Crop {
            x: 4,
            y: 20,
            w: 300,
            h: 190,
        };
        assert_eq!(
            a.union(b),
            Crop {
                x: 0,
                y: 20,
                w: 320,
                h: 190
            }
        );
        assert!(
            !Crop {
                x: 10,
                y: 0,
                w: 320,
                h: 240
            }
            .fits(320, 240)
        );
    }

    #[test]
    fn measure_rejects_inconsistent_buffers() {
        assert!(Profile::measure(&[0; 100], 320, 240, 1280).is_none());
        assert!(Profile::measure(&vec![0; 1280 * 240], 320, 240, 1000).is_none());
        assert!(Profile::measure(&[0; 64], 4, 4, 16).is_none());
    }
}

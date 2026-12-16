//! The same vector geometry is rasterized at the real target size, both in the
//! executable's Windows icon resource and in the window. No stretched bitmaps.
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point,
    SpreadMode, Transform,
};

pub fn color(c: u32) -> Color {
    Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, 255)
}

pub fn flat(c: u32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(c));
    paint
}

pub fn wash(from: u32, to: u32, w: f32, h: f32) -> Paint<'static> {
    let mut paint = flat(from);
    if let Some(g) = LinearGradient::new(
        Point::from_xy(0., 0.),
        Point::from_xy(w, h),
        vec![
            GradientStop::new(0., color(from)),
            GradientStop::new(1., color(to)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        paint.shader = g;
    }
    paint
}

pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut path = PathBuilder::new();
    let r = r.min(w / 2.).min(h / 2.).max(0.);
    let a = r * 0.552_284_8;
    let (xx, yy) = (x + w, y + h);
    path.move_to(x + r, y);
    path.line_to(xx - r, y);
    path.cubic_to(xx - r + a, y, xx, y + r - a, xx, y + r);
    path.line_to(xx, yy - r);
    path.cubic_to(xx, yy - r + a, xx - r + a, yy, xx - r, yy);
    path.line_to(x + r, yy);
    path.cubic_to(x + r - a, yy, x, yy - r + a, x, yy - r);
    path.line_to(x, y + r);
    path.cubic_to(x, y + r - a, x + r - a, y, x + r, y);
    path.close();
    path.finish().expect("fixed nonempty rounded path")
}

pub fn triangle(x: f32, y: f32, w: f32, h: f32) -> Path {
    let mut p = PathBuilder::new();
    let r = h * 0.085;
    p.move_to(x, y + r);
    p.quad_to(x, y - r * 0.35, x + r, y + r * 0.16);
    p.line_to(x + w - r * 0.45, y + h / 2. - r * 0.83);
    p.quad_to(
        x + w + r * 0.73,
        y + h / 2.,
        x + w - r * 0.45,
        y + h / 2. + r * 0.83,
    );
    p.line_to(x + r, y + h - r * 0.16);
    p.quad_to(x, y + h + r * 0.35, x, y + h - r);
    p.close();
    p.finish().expect("fixed nonempty play path")
}

pub fn fill(p: &mut Pixmap, shape: &Path, paint: &Paint<'_>) {
    p.fill_path(shape, paint, FillRule::Winding, Transform::identity(), None);
}

pub fn mark(size: u32, back: Option<u32>) -> Pixmap {
    let mut p = Pixmap::new(size, size).expect("fixed icon size");
    if let Some(back) = back {
        p.fill(color(back));
    }
    let d = size as f32;
    fill(
        &mut p,
        &rounded(0., 0., d, d, d * 0.24),
        &wash(0x9dffdc, 0x31d1df, d, d),
    );
    let ink = flat(0x08262c);
    let snap = |v: f32| (v * d / 64.).round();
    let (l, t) = (snap(15.), snap(15.));
    let stroke = snap(8.).max(2.);
    for (x, y, w, h) in [
        (l, t, stroke, snap(49.) - t),
        (l, t, snap(46.) - l, stroke),
        (l, snap(29.), snap(33.) - l, stroke),
    ] {
        fill(&mut p, &rounded(x, y, w, h, stroke * 0.12), &ink);
    }
    fill(
        &mut p,
        &triangle(snap(37.), snap(29.), snap(16.), snap(20.)),
        &ink,
    );
    p
}

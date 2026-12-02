//! CPU compositing on RGBA8 (straight alpha) images: affine layer drawing with bilinear sampling, crop, rounded
//! corners, opacity and blend modes, and colour grading. Rows are processed in parallel.

use rayon::prelude::*;

use crate::eval::{Blend, Grade};

/// An RGBA8 image, straight alpha, tightly packed.
#[derive(Debug, Clone, PartialEq)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl Rgba {
    pub fn new(w: u32, h: u32) -> Self {
        Rgba { w, h, data: vec![0; (w * h * 4) as usize] }
    }

    pub fn filled(w: u32, h: u32, c: [u8; 4]) -> Self {
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            data.extend_from_slice(&c);
        }
        Rgba { w, h, data }
    }

    pub fn px(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.w + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }

    pub fn clear(&mut self, c: [u8; 4]) {
        for p in self.data.chunks_exact_mut(4) {
            p.copy_from_slice(&c);
        }
    }
}

/// Where a source image goes: centre in destination pixels, destination pixels per source pixel (negative `sx`
/// mirrors), rotation in degrees (clockwise).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub cx: f64,
    pub cy: f64,
    pub sx: f64,
    pub sy: f64,
    pub rotation: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawParams {
    pub opacity: f32,
    pub blend: Blend,
    /// top, right, bottom, left in percent of the source.
    pub crop: [f32; 4],
    /// Corner radius in source pixels.
    pub radius: f32,
}

impl Default for DrawParams {
    fn default() -> Self {
        DrawParams { opacity: 1.0, blend: Blend::Normal, crop: [0.0; 4], radius: 0.0 }
    }
}

/// Separable blend of one channel (backdrop `d`, source `s`, both 0..1).
#[inline]
fn blend_ch(mode: Blend, d: f32, s: f32) -> f32 {
    match mode {
        Blend::Multiply => d * s,
        Blend::Screen => 1.0 - (1.0 - d) * (1.0 - s),
        Blend::Overlay => hard_light(s, d),
        Blend::Darken => d.min(s),
        Blend::Lighten => d.max(s),
        Blend::ColorDodge => {
            if d <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (d / (1.0 - s)).min(1.0)
            }
        }
        Blend::ColorBurn => {
            if d >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - d) / s).min(1.0)
            }
        }
        Blend::HardLight => hard_light(d, s),
        Blend::SoftLight => {
            if s <= 0.5 {
                d - (1.0 - 2.0 * s) * d * (1.0 - d)
            } else {
                let g = if d <= 0.25 { ((16.0 * d - 12.0) * d + 4.0) * d } else { d.sqrt() };
                d + (2.0 * s - 1.0) * (g - d)
            }
        }
        Blend::Difference => (d - s).abs(),
        Blend::Exclusion => d + s - 2.0 * d * s,
        Blend::Add => (d + s).min(1.0),
        Blend::Normal | Blend::Hue | Blend::Saturation | Blend::Color | Blend::Luminosity => s,
    }
}

#[inline]
fn hard_light(d: f32, s: f32) -> f32 {
    if s <= 0.5 { d * 2.0 * s } else { 1.0 - (1.0 - d) * (1.0 - (2.0 * s - 1.0)) }
}

#[inline]
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut o = c;
    for v in &mut o {
        if n < 0.0 && l - n > 1e-6 {
            *v = l + (*v - l) * l / (l - n);
        }
        if x > 1.0 && x - l > 1e-6 {
            *v = l + (*v - l) * (1.0 - l) / (x - l);
        }
    }
    o
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if x - n <= 1e-6 {
        return [0.0; 3];
    }
    c.map(|v| (v - n) * s / (x - n))
}

/// Blends a source colour onto a backdrop colour (both straight RGB in 0..1).
fn blend_rgb(mode: Blend, d: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    match mode {
        Blend::Hue => set_lum(set_sat(s, sat(d)), lum(d)),
        Blend::Saturation => set_lum(set_sat(d, sat(s)), lum(d)),
        Blend::Color => set_lum(s, lum(d)),
        Blend::Luminosity => set_lum(d, lum(s)),
        _ => [blend_ch(mode, d[0], s[0]), blend_ch(mode, d[1], s[1]), blend_ch(mode, d[2], s[2])],
    }
}

/// Composites `s` (straight RGB in 0..1, alpha `a` already including opacity and coverage) over destination pixel.
#[inline]
fn put(dst: &mut [u8], s: [f32; 3], a: f32, mode: Blend) {
    if a <= 0.0 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    // Straight-alpha "over": on an opaque destination this is d·(1−a) + b·a; on a transparent one (offscreen
    // layers) the colour stays unpremultiplied.
    let oa = a + da * (1.0 - a);
    let backdrop = [dst[0] as f32 / 255.0, dst[1] as f32 / 255.0, dst[2] as f32 / 255.0];
    let blended = if mode == Blend::Normal { s } else { blend_rgb(mode, backdrop, s) };
    for c in 0..3 {
        let d = backdrop[c];
        let b = blended[c];
        // Over a transparent destination the blend mode has nothing to act on: use the source colour.
        let b = b * da + s[c] * (1.0 - da);
        dst[c] = (((d * da * (1.0 - a) + b * a) / oa.max(1e-6)) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    }
    dst[3] = (oa * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
}

#[inline]
fn sample(src: &Rgba, u: f64, v: f64) -> [f32; 4] {
    // Bilinear, clamped to the edge; u, v in source pixel coordinates (pixel centres at +0.5).
    let x = (u - 0.5).clamp(0.0, (src.w - 1) as f64);
    let y = (v - 0.5).clamp(0.0, (src.h - 1) as f64);
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(src.w - 1), (y0 + 1).min(src.h - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let p = |x: u32, y: u32| {
        let i = ((y * src.w + x) * 4) as usize;
        [src.data[i] as f32, src.data[i + 1] as f32, src.data[i + 2] as f32, src.data[i + 3] as f32]
    };
    let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
    let mut o = [0f32; 4];
    for k in 0..4 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        o[k] = (top + (bot - top) * fy) / 255.0;
    }
    o
}

/// A projective map from the unit square to a quad (add-viewer-interaction-and-text-fills design D7): `(s, t)` in
/// 0..1 goes to `((a s + b t + c) / w, (d s + e t + f) / w)` with `w = g s + h t + 1`. Corner order: (0,0), (1,0),
/// (1,1), (0,1) go to `q[0]` … `q[3]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Homography {
    m: [f64; 9],
}

impl Homography {
    /// The map from the unit square onto `q`; `None` when the quad is degenerate.
    pub fn square_to(q: [[f64; 2]; 4]) -> Option<Homography> {
        let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = q;
        let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
        let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
        let (g, h) = if dx3.abs() < 1e-12 && dy3.abs() < 1e-12 {
            (0.0, 0.0)
        } else {
            let den = dx1 * dy2 - dx2 * dy1;
            if den.abs() < 1e-12 {
                return None;
            }
            ((dx3 * dy2 - dx2 * dy3) / den, (dx1 * dy3 - dx3 * dy1) / den)
        };
        let m = [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h, 1.0];
        let hom = Homography { m };
        (hom.det().abs() > 1e-12).then_some(hom)
    }

    fn det(&self) -> f64 {
        let m = &self.m;
        m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6])
    }

    /// The point of the quad at unit-square coordinates `(s, t)`.
    pub fn apply(&self, s: f64, t: f64) -> [f64; 2] {
        let m = &self.m;
        let w = m[6] * s + m[7] * t + m[8];
        [(m[0] * s + m[1] * t + m[2]) / w, (m[3] * s + m[4] * t + m[5]) / w]
    }

    /// The unit-square coordinates of the quad point `(x, y)` (the inverse map).
    pub fn invert(&self, x: f64, y: f64) -> [f64; 2] {
        let m = &self.m;
        // Adjugate times (x, y, 1); the determinant cancels.
        let s = (m[4] * m[8] - m[5] * m[7]) * x + (m[2] * m[7] - m[1] * m[8]) * y + (m[1] * m[5] - m[2] * m[4]);
        let t = (m[5] * m[6] - m[3] * m[8]) * x + (m[0] * m[8] - m[2] * m[6]) * y + (m[2] * m[3] - m[0] * m[5]);
        let w = (m[3] * m[7] - m[4] * m[6]) * x + (m[1] * m[6] - m[0] * m[7]) * y + (m[0] * m[4] - m[1] * m[3]);
        [s / w, t / w]
    }
}

/// Draws all of `src` into the quad `q` of `dst` (its top-left, top-right, bottom-right and bottom-left corners):
/// inverse homography with bilinear sampling, opacity and blend mode (perspective tilt; crop and corner radius are not
/// used). A degenerate quad draws nothing.
pub fn draw_quad(dst: &mut Rgba, src: &Rgba, q: [[f64; 2]; 4], p: &DrawParams) {
    if src.w == 0 || src.h == 0 || p.opacity <= 0.0 {
        return;
    }
    let Some(hom) = Homography::square_to(q) else { return };
    let (sw, sh) = (src.w as f64, src.h as f64);
    let xs = q.map(|c| c[0]);
    let ys = q.map(|c| c[1]);
    let min = |v: [f64; 4]| v.iter().copied().fold(f64::MAX, f64::min);
    let max = |v: [f64; 4]| v.iter().copied().fold(f64::MIN, f64::max);
    let x0 = min(xs).floor().max(0.0) as u32;
    let y0 = min(ys).floor().max(0.0) as u32;
    let x1 = (max(xs).ceil().max(0.0) as u32).min(dst.w);
    let y1 = (max(ys).ceil().max(0.0) as u32).min(dst.h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (opacity, blend) = (p.opacity, p.blend);
    let dw = dst.w as usize;
    dst.data.par_chunks_exact_mut(dw * 4).enumerate().skip(y0 as usize).take((y1 - y0) as usize).for_each(
        |(y, row)| {
            for x in x0..x1 {
                let [s, t] = hom.invert(x as f64 + 0.5, y as f64 + 0.5);
                if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                    continue;
                }
                let px = sample(src, s * sw, t * sh);
                let i = x as usize * 4;
                put(&mut row[i..i + 4], [px[0], px[1], px[2]], px[3] * opacity, blend);
            }
        },
    );
}

/// Draws `src` onto `dst`.
pub fn draw(dst: &mut Rgba, src: &Rgba, place: Place, p: &DrawParams) {
    if src.w == 0 || src.h == 0 || p.opacity <= 0.0 || place.sx == 0.0 || place.sy == 0.0 {
        return;
    }
    let (sw, sh) = (src.w as f64, src.h as f64);
    let crop_l = sw * p.crop[3] as f64 / 100.0;
    let crop_r = sw - sw * p.crop[1] as f64 / 100.0;
    let crop_t = sh * p.crop[0] as f64 / 100.0;
    let crop_b = sh - sh * p.crop[2] as f64 / 100.0;
    if crop_r <= crop_l || crop_b <= crop_t {
        return;
    }
    let no_crop = p.crop == [0.0; 4] && p.radius <= 0.0;

    // Fast path: unscaled, unrotated, unmirrored, pixel-aligned.
    let ox = place.cx - sw / 2.0;
    let oy = place.cy - sh / 2.0;
    if no_crop
        && place.rotation == 0.0
        && (place.sx - 1.0).abs() < 1e-9
        && (place.sy - 1.0).abs() < 1e-9
        && (ox - ox.round()).abs() < 1e-6
        && (oy - oy.round()).abs() < 1e-6
    {
        let (ox, oy) = (ox.round() as i64, oy.round() as i64);
        let dw = dst.w as i64;
        let x0 = ox.max(0);
        let x1 = (ox + src.w as i64).min(dw);
        if x1 <= x0 {
            return;
        }
        let opacity = p.opacity;
        let blend = p.blend;
        dst.data.par_chunks_exact_mut((dst.w * 4) as usize).enumerate().for_each(|(y, row)| {
            let sy = y as i64 - oy;
            if sy < 0 || sy >= src.h as i64 {
                return;
            }
            let srow = &src.data[(sy as usize * src.w as usize * 4)..][..src.w as usize * 4];
            for x in x0..x1 {
                let si = ((x - ox) * 4) as usize;
                let s = &srow[si..si + 4];
                let a = s[3] as f32 / 255.0 * opacity;
                let d = &mut row[(x * 4) as usize..(x * 4 + 4) as usize];
                if a >= 1.0 && blend == Blend::Normal {
                    d.copy_from_slice(s);
                    continue;
                }
                put(d, [s[0] as f32 / 255.0, s[1] as f32 / 255.0, s[2] as f32 / 255.0], a, blend);
            }
        });
        return;
    }

    // General path: inverse-map every destination pixel of the transformed source's bounding box.
    let th = place.rotation.to_radians();
    let (sin, cos) = th.sin_cos();
    let corners = [(crop_l, crop_t), (crop_r, crop_t), (crop_l, crop_b), (crop_r, crop_b)];
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (u, v) in corners {
        let (lx, ly) = ((u - sw / 2.0) * place.sx, (v - sh / 2.0) * place.sy);
        let (x, y) = (lx * cos - ly * sin + place.cx, lx * sin + ly * cos + place.cy);
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    }
    let x0 = minx.floor().max(0.0) as u32;
    let y0 = miny.floor().max(0.0) as u32;
    let x1 = (maxx.ceil().max(0.0) as u32).min(dst.w);
    let y1 = (maxy.ceil().max(0.0) as u32).min(dst.h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let radius = p.radius as f64;
    let (opacity, blend) = (p.opacity, p.blend);
    let dw = dst.w as usize;
    dst.data.par_chunks_exact_mut(dw * 4).enumerate().skip(y0 as usize).take((y1 - y0) as usize).for_each(
        |(y, row)| {
            let dy = y as f64 + 0.5 - place.cy;
            for x in x0..x1 {
                let dx = x as f64 + 0.5 - place.cx;
                // Inverse rotation, then inverse scale, into source coordinates.
                let rx = dx * cos + dy * sin;
                let ry = -dx * sin + dy * cos;
                let u = rx / place.sx + sw / 2.0;
                let v = ry / place.sy + sh / 2.0;
                if u < crop_l || u >= crop_r || v < crop_t || v >= crop_b {
                    continue;
                }
                let mut cover = 1.0f32;
                if radius > 0.0 {
                    let cxr = if u < crop_l + radius {
                        crop_l + radius
                    } else if u > crop_r - radius {
                        crop_r - radius
                    } else {
                        u
                    };
                    let cyr = if v < crop_t + radius {
                        crop_t + radius
                    } else if v > crop_b - radius {
                        crop_b - radius
                    } else {
                        v
                    };
                    let dist = ((u - cxr).powi(2) + (v - cyr).powi(2)).sqrt();
                    cover = (radius - dist + 0.5).clamp(0.0, 1.0) as f32;
                    if cover <= 0.0 {
                        continue;
                    }
                }
                let s = sample(src, u, v);
                let i = x as usize * 4;
                put(&mut row[i..i + 4], [s[0], s[1], s[2]], s[3] * opacity * cover, blend);
            }
        },
    );
}

/// Applies a colour grade in place (all pixels).
pub fn grade(img: &mut Rgba, g: &Grade) {
    let lut = grade_tables(g);
    let sat = 1.0 + g.saturation;
    let vib = g.vibrance;
    img.data.par_chunks_exact_mut(4).for_each(|p| {
        let mut rgb = [lut[0][p[0] as usize] as f32, lut[1][p[1] as usize] as f32, lut[2][p[2] as usize] as f32];
        if sat != 1.0 || vib != 0.0 {
            let l = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
            let mx = rgb[0].max(rgb[1]).max(rgb[2]);
            let mn = rgb[0].min(rgb[1]).min(rgb[2]);
            let cur = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
            let s = sat * (1.0 + vib * (1.0 - cur));
            for v in rgb.iter_mut() {
                *v = l + (*v - l) * s;
            }
        }
        for c in 0..3 {
            p[c] = (rgb[c] + 0.5).clamp(0.0, 255.0) as u8;
        }
    });
}

/// A grade's per-channel tone curves as lookup tables (exposure, temperature and tint, brightness, contrast,
/// shadows and highlights, gamma); saturation and vibrance are applied after them. Shared with GPU backends.
pub fn grade_tables(g: &Grade) -> [[u8; 256]; 3] {
    // Per-channel tone curve as a lookup table: exposure, brightness, contrast, gamma, shadows/highlights.
    let mut lut = [[0u8; 256]; 3];
    let gain = 2f32.powf(g.exposure);
    let warm = [1.0 + 0.12 * g.temperature, 1.0 - 0.10 * g.tint, 1.0 - 0.12 * g.temperature];
    let gamma = 1.0 / (1.0 + g.gamma).max(0.1);
    for (c, table) in lut.iter_mut().enumerate() {
        for (i, out) in table.iter_mut().enumerate() {
            let mut v = i as f32 / 255.0;
            v *= gain * warm[c];
            v += g.brightness * 0.5;
            v = (v - 0.5) * (1.0 + g.contrast) + 0.5;
            v += g.shadows * 0.25 * (1.0 - v).max(0.0).powi(2) + g.highlights * 0.25 * v.max(0.0).powi(2);
            v = v.clamp(0.0, 1.0).powf(gamma);
            *out = (v * 255.0 + 0.5) as u8;
        }
    }
    lut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_path_copies_and_blends() {
        let mut dst = Rgba::filled(8, 8, [0, 0, 0, 255]);
        let src = Rgba::filled(4, 4, [200, 100, 50, 255]);
        draw(&mut dst, &src, Place { cx: 4.0, cy: 4.0, sx: 1.0, sy: 1.0, rotation: 0.0 }, &DrawParams::default());
        assert_eq!(dst.px(2, 2), [200, 100, 50, 255]);
        assert_eq!(dst.px(1, 1), [0, 0, 0, 255]);
        let half = DrawParams { opacity: 0.5, ..Default::default() };
        let mut dst = Rgba::filled(8, 8, [0, 0, 0, 255]);
        draw(&mut dst, &src, Place { cx: 4.0, cy: 4.0, sx: 1.0, sy: 1.0, rotation: 0.0 }, &half);
        assert_eq!(dst.px(3, 3), [100, 50, 25, 255]);
    }

    #[test]
    fn scaled_rotated_mirrored_and_cropped() {
        // Left half red, right half blue; mirrored → left blue.
        let mut src = Rgba::new(4, 2);
        for y in 0..2 {
            for x in 0..4 {
                let i = ((y * 4 + x) * 4) as usize;
                src.data[i..i + 4].copy_from_slice(if x < 2 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
            }
        }
        let mut dst = Rgba::filled(16, 16, [0, 0, 0, 255]);
        draw(&mut dst, &src, Place { cx: 8.0, cy: 8.0, sx: -2.0, sy: 2.0, rotation: 0.0 }, &DrawParams::default());
        assert_eq!(dst.px(1, 8), [0, 0, 0, 255]);
        assert_eq!(dst.px(5, 8)[2], 255, "left side is blue when mirrored");
        assert_eq!(dst.px(10, 8)[0], 255);
        // 90° rotation turns the strip vertical.
        let mut dst = Rgba::filled(16, 16, [0, 0, 0, 255]);
        draw(&mut dst, &src, Place { cx: 8.0, cy: 8.0, sx: 2.0, sy: 2.0, rotation: 90.0 }, &DrawParams::default());
        assert_eq!(dst.px(8, 5)[0], 255, "red on top after 90° clockwise");
        assert_eq!(dst.px(8, 10)[2], 255);
        assert_eq!(dst.px(2, 8), [0, 0, 0, 255]);
        // Crop the right 50 %: only red remains.
        let mut dst = Rgba::filled(16, 16, [0, 0, 0, 255]);
        let p = DrawParams { crop: [0.0, 50.0, 0.0, 0.0], ..Default::default() };
        draw(&mut dst, &src, Place { cx: 8.0, cy: 8.0, sx: 2.0, sy: 2.0, rotation: 0.0 }, &p);
        assert_eq!(dst.px(9, 8), [0, 0, 0, 255]);
        assert_eq!(dst.px(5, 8)[0], 255);
    }

    #[test]
    fn blend_modes() {
        let src = Rgba::filled(2, 2, [128, 128, 128, 255]);
        let mut dst = Rgba::filled(2, 2, [255, 64, 0, 255]);
        let p = DrawParams { blend: Blend::Multiply, ..Default::default() };
        draw(&mut dst, &src, Place { cx: 1.0, cy: 1.0, sx: 1.0, sy: 1.0, rotation: 0.0 }, &p);
        assert_eq!(dst.px(0, 0), [128, 32, 0, 255]);
        let mut dst = Rgba::filled(2, 2, [255, 64, 0, 255]);
        let p = DrawParams { blend: Blend::Screen, ..Default::default() };
        draw(&mut dst, &src, Place { cx: 1.0, cy: 1.0, sx: 1.0, sy: 1.0, rotation: 0.0 }, &p);
        assert_eq!(dst.px(0, 0), [255, 160, 128, 255]);
    }

    #[test]
    fn every_schema_blend_mode_is_rendered() {
        for &name in ove_core::schema::BLEND_MODES {
            let mode = Blend::parse(Some(name));
            assert_eq!(mode == Blend::Normal, name == "normal", "{name} must not fall back to normal");
        }
    }

    #[test]
    fn blend_formulas() {
        let (d, s) = ([0.8, 0.4, 0.1], [0.5, 0.25, 0.9]);
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        assert!(near(blend_rgb(Blend::Difference, d, s), [0.3, 0.15, 0.8]));
        assert!(near(blend_rgb(Blend::Exclusion, d, s), [0.5, 0.45, 0.82]));
        // Overlay is hard light with the layers swapped.
        assert!(near(blend_rgb(Blend::Overlay, d, s), blend_rgb(Blend::HardLight, s, d)));
        assert!(near(blend_rgb(Blend::HardLight, d, s), [0.8, 0.2, 1.0 - 0.9 * 0.2]));
        // Colour dodge and burn are distinct from add.
        assert!(near(blend_rgb(Blend::ColorDodge, d, s), [1.0, 0.4 / 0.75, 1.0]));
        assert!(near(blend_rgb(Blend::ColorBurn, d, s), [1.0 - 0.4, 0.0, 1.0 - (0.9f32 / 0.9).min(1.0)]));
        // Soft light at 0.5 leaves the backdrop unchanged.
        assert!(near(blend_rgb(Blend::SoftLight, d, [0.5; 3]), d));
        // Luminosity keeps the source luminance; colour keeps the backdrop luminance.
        assert!((lum(blend_rgb(Blend::Luminosity, d, s)) - lum(s)).abs() < 1e-4);
        assert!((lum(blend_rgb(Blend::Color, d, s)) - lum(d)).abs() < 1e-4);
        assert!((lum(blend_rgb(Blend::Hue, d, s)) - lum(d)).abs() < 1e-4);
        // Saturation of a grey source makes the result grey.
        let g = blend_rgb(Blend::Saturation, d, [0.5; 3]);
        assert!((g[0] - g[1]).abs() < 1e-4 && (g[1] - g[2]).abs() < 1e-4);
    }

    #[test]
    fn grade_changes_pixels_predictably() {
        let mut img = Rgba::filled(2, 2, [100, 150, 200, 255]);
        grade(&mut img, &Grade { saturation: -1.0, ..Default::default() });
        let p = img.px(0, 0);
        assert!(p[0] == p[1] && p[1] == p[2], "fully desaturated is grey: {p:?}");
        let mut img = Rgba::filled(2, 2, [100, 100, 100, 255]);
        grade(&mut img, &Grade { exposure: 1.0, ..Default::default() });
        assert_eq!(img.px(0, 0)[0], 200);
        let mut img = Rgba::filled(2, 2, [100, 100, 100, 255]);
        grade(&mut img, &Grade { temperature: 1.0, ..Default::default() });
        let p = img.px(0, 0);
        assert!(p[0] > 100 && p[2] < 100);
    }
}

//! Gaussian blur of a layer (an item's `gaussianBlur`, add-markers-keyframe-lanes-and-versions task 3.5).
//!
//! The radius is the standard deviation of the Gaussian in reference pixels, as a CSS `blur()` length is; the
//! renderer scales it to canvas pixels. The blur is separable (a horizontal pass into float, then a vertical pass)
//! and works on premultiplied alpha, so transparent surroundings do not darken the edges; outside the image counts as
//! transparent. Each output pixel sums its taps in a fixed order with host-computed weights, so the GPU backend can
//! repeat the arithmetic and stay within the parity tolerance.

use rayon::prelude::*;

use crate::canvas::Rgba;

/// Below this standard deviation (canvas pixels) a blur changes nothing visible and is skipped.
pub const MIN_SIGMA: f32 = 0.3;
/// The largest standard deviation drawn (canvas pixels); larger values are clamped (a 4K frame at 1600 taps).
pub const MAX_SIGMA: f32 = 400.0;

/// Normalised weights for taps −n..=n (n = ⌈3σ⌉), or `None` when `sigma` is too small to change anything.
pub fn kernel(sigma: f32) -> Option<Vec<f32>> {
    if !sigma.is_finite() || sigma < MIN_SIGMA {
        return None;
    }
    let sigma = sigma.min(MAX_SIGMA);
    let n = (sigma * 3.0).ceil() as i32;
    let two_s2 = 2.0 * sigma * sigma;
    let mut k: Vec<f32> = (-n..=n).map(|i| (-((i * i) as f32) / two_s2).exp()).collect();
    let sum: f32 = k.iter().sum();
    for v in &mut k {
        *v /= sum;
    }
    Some(k)
}

/// Blurs `img` in place with standard deviation `sigma` canvas pixels.
pub fn gaussian(img: &mut Rgba, sigma: f32) {
    let Some(k) = kernel(sigma) else { return };
    let (w, h) = (img.w as usize, img.h as usize);
    if w == 0 || h == 0 {
        return;
    }
    let n = (k.len() / 2) as i64;
    // Premultiplied, in code values: colour × alpha (both 0..255), alpha.
    let pre: Vec<[f32; 4]> = img
        .data
        .chunks_exact(4)
        .map(|p| {
            let a = p[3] as f32;
            [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, a]
        })
        .collect();
    let mut mid = vec![[0f32; 4]; w * h];
    mid.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let mut acc = [0f32; 4];
            for (i, wt) in k.iter().enumerate() {
                let sx = x as i64 + i as i64 - n;
                if sx < 0 || sx >= w as i64 {
                    continue;
                }
                let p = pre[y * w + sx as usize];
                for c in 0..4 {
                    acc[c] += wt * p[c];
                }
            }
            *out = acc;
        }
    });
    img.data.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let mut acc = [0f32; 4];
            for (i, wt) in k.iter().enumerate() {
                let sy = y as i64 + i as i64 - n;
                if sy < 0 || sy >= h as i64 {
                    continue;
                }
                let p = mid[sy as usize * w + x];
                for c in 0..4 {
                    acc[c] += wt * p[c];
                }
            }
            let px = &mut row[x * 4..x * 4 + 4];
            px.copy_from_slice(&unpremultiply(acc));
        }
    });
}

/// A summed premultiplied pixel back to straight RGBA8.
fn unpremultiply(acc: [f32; 4]) -> [u8; 4] {
    let a = acc[3];
    if a <= 0.0 {
        return [0; 4];
    }
    let c = |v: f32| ((v / a).clamp(0.0, 255.0) + 0.5) as u8;
    [c(acc[0]), c(acc[1]), c(acc[2]), (a.clamp(0.0, 255.0) + 0.5) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_is_normalised_and_symmetric() {
        let k = kernel(2.0).unwrap();
        assert_eq!(k.len(), 13);
        assert!((k.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert_eq!(k[0], k[12]);
        assert!(kernel(0.1).is_none() && kernel(f32::NAN).is_none());
    }

    #[test]
    fn flat_opaque_image_stays_flat_and_edges_do_not_darken() {
        let mut img = Rgba::filled(40, 20, [200, 100, 50, 255]);
        gaussian(&mut img, 3.0);
        // The edges lose alpha (outside is transparent), never colour.
        assert!(img.data.chunks_exact(4).all(|p| p[0].abs_diff(200) <= 1 && p[1].abs_diff(100) <= 1));
        assert_eq!(img.px(20, 10)[3], 255);
        assert!(img.px(0, 0)[3] < 255);
    }

    #[test]
    fn a_hard_edge_becomes_a_gaussian_ramp() {
        // White left half, transparent right half: alpha across the edge follows the Gaussian's integral.
        let mut img = Rgba::new(64, 64);
        for y in 0..64 {
            for x in 0..32 {
                let i = ((y * 64 + x) * 4) as usize;
                img.data[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        gaussian(&mut img, 4.0);
        let a = |x: u32| img.px(x, 32)[3] as f32 / 255.0;
        assert!((a(31) + a(32) - 1.0).abs() < 0.02, "symmetric about the edge");
        assert!(a(24) > 0.95 && a(40) < 0.05, "two sigma out it is nearly settled");
        assert!(img.px(33, 32)[0] == 255, "the colour of the blurred edge stays white");
    }
}

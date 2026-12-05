//! Blur passes: a separable Gaussian (used for the sharpen / shadows / structure inputs)
//! and an exact port of Instagram's variable-radius tilt-shift shader.

use super::frame::{Frame, quantize};
use super::glsl::V3;
use rayon::prelude::*;

/// Separable Gaussian blur with clamp-to-edge. Small sigmas use an exact kernel;
/// large ones use the standard three-box approximation so cost doesn't depend on radius.
pub fn gaussian(src: &Frame, sigma: f32) -> Vec<V3> {
    let (w, h) = (src.w, src.h);
    let mut buf: Vec<V3> = (0..w * h).map(|i| src.get(i % w, i / w)).collect();
    if sigma < 0.3 {
        return buf;
    }
    blur_rows(&mut buf, w, h, sigma);
    let mut t = transpose(&buf, w, h);
    blur_rows(&mut t, h, w, sigma);
    buf = transpose(&t, h, w);
    buf
}

fn blur_rows(buf: &mut [V3], w: usize, _h: usize, sigma: f32) {
    if sigma <= 6.0 {
        let radius = (sigma * 3.0).ceil() as isize;
        let kernel: Vec<f32> = (-radius..=radius)
            .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
            .collect();
        let norm: f32 = kernel.iter().sum();
        buf.par_chunks_mut(w).for_each(|row| {
            let src = row.to_vec();
            for (x, out) in row.iter_mut().enumerate() {
                let mut acc = [0.0f32; 3];
                for (k, wt) in kernel.iter().enumerate() {
                    let sx = (x as isize + k as isize - radius).clamp(0, w as isize - 1) as usize;
                    for c in 0..3 {
                        acc[c] += src[sx][c] * wt;
                    }
                }
                *out = [acc[0] / norm, acc[1] / norm, acc[2] / norm];
            }
        });
    } else {
        for box_w in boxes_for_gauss(sigma) {
            let r = (box_w - 1) / 2;
            buf.par_chunks_mut(w).for_each(|row| box_row(row, r));
        }
    }
}

/// Running-sum box blur of radius `r` along one row, clamp-to-edge.
fn box_row(row: &mut [V3], r: usize) {
    let w = row.len() as isize;
    let src = row.to_vec();
    let r = r as isize;
    let inv = 1.0 / (2 * r + 1) as f32;
    let at = |i: isize| src[i.clamp(0, w - 1) as usize];
    let mut acc = [0.0f32; 3];
    for i in -r..=r {
        let p = at(i);
        for c in 0..3 {
            acc[c] += p[c];
        }
    }
    for x in 0..w {
        row[x as usize] = [acc[0] * inv, acc[1] * inv, acc[2] * inv];
        let add = at(x + r + 1);
        let sub = at(x - r);
        for c in 0..3 {
            acc[c] += add[c] - sub[c];
        }
    }
}

/// Box widths whose three-pass convolution approximates a Gaussian (Kovesi / Ivan Kutskir).
fn boxes_for_gauss(sigma: f32) -> [usize; 3] {
    let n = 3.0;
    let w_ideal = ((12.0 * sigma * sigma / n) + 1.0).sqrt();
    let mut wl = w_ideal.floor() as usize;
    if wl.is_multiple_of(2) {
        wl -= 1;
    }
    let wu = wl + 2;
    let wl_f = wl as f32;
    let m_ideal =
        (12.0 * sigma * sigma - n * wl_f * wl_f - 4.0 * n * wl_f - 3.0 * n) / (-4.0 * wl_f - 4.0);
    let m = m_ideal.round() as usize;
    let mut out = [0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        *o = if i < m { wl } else { wu };
    }
    out
}

fn transpose(buf: &[V3], w: usize, h: usize) -> Vec<V3> {
    let mut out = vec![[0.0; 3]; w * h];
    out.par_chunks_mut(h).enumerate().for_each(|(x, col)| {
        for (y, o) in col.iter_mut().enumerate() {
            *o = buf[y * w + x];
        }
    });
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TiltShape {
    /// `blurMode == 0`: a band through `origin` at angle `theta`.
    Linear { theta: f32 },
    /// `blurMode == 1`: a circle around `origin`.
    Radial,
}

/// One direction of `BlurDynamicFixedLoop` (tilt shift). `origin` and `outer_radius`
/// are in `staticTexCoord` units (t measured from the bottom edge).
pub fn tilt_shift_pass(
    src: &Frame,
    shape: TiltShape,
    origin: (f32, f32),
    outer_radius: f32,
    horizontal: bool,
) -> Frame {
    let dimension = if horizontal { src.w } else { src.h } as f32;
    let base_sigma = dimension / 352.0 * 2.1;
    let threshold = 0.05;
    src.map_pixels_xy(|x, y, s, t, texel| {
        let d = match shape {
            TiltShape::Linear { theta } => {
                let n = (theta.sin(), -theta.cos());
                ((s - origin.0) * n.0 + (t - origin.1) * n.1).abs() / (n.0 * n.0 + n.1 * n.1).sqrt()
            }
            TiltShape::Radial => ((s - origin.0).powi(2) + (t - origin.1).powi(2)).sqrt(),
        };
        let b = (d / outer_radius).clamp(0.0, 1.0);
        let sigma = base_sigma * b;
        if sigma < 0.01 {
            return texel;
        }
        // Forward-differenced incremental Gaussian, two taps per iteration merged into one bilinear fetch.
        let mut g = [
            1.0 / (2.506628014 * sigma),
            (-0.5 / sigma.powi(2)).exp(),
            0.0,
        ];
        g[2] = g[1] * g[1];
        let mut avg = [texel[0] * g[0], texel[1] * g[0], texel[2] * g[0]];
        let mut cumulative = g[0];
        let mut index = 1.0f32;
        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
        for _ in 0..12 {
            if cumulative >= 1.0 - threshold {
                break;
            }
            g[0] *= g[1];
            g[1] *= g[2];
            let left = g[0];
            g[0] *= g[1];
            g[1] *= g[2];
            let right = g[0];
            let weight = left + right;
            cumulative += 2.0 * weight;
            let off = right / weight + index;
            let (a, b) = if horizontal {
                (src.sample_px(cx - off, cy), src.sample_px(cx + off, cy))
            } else {
                (src.sample_px(cx, cy - off), src.sample_px(cx, cy + off))
            };
            for c in 0..3 {
                avg[c] += (a[c] + b[c]) * weight;
            }
            index += 2.0;
        }
        [
            avg[0] / cumulative,
            avg[1] / cumulative,
            avg[2] / cumulative,
        ]
    })
}

impl Frame {
    /// Like [`Frame::map_pixels`] but also passes integer pixel coordinates.
    pub fn map_pixels_xy<F>(&self, f: F) -> Frame
    where
        F: Fn(usize, usize, f32, f32, V3) -> V3 + Sync,
    {
        let (w, h) = (self.w, self.h);
        let mut px = vec![[0u8; 3]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let t = 1.0 - (y as f32 + 0.5) / h as f32;
            for (x, out) in row.iter_mut().enumerate() {
                let s = (x as f32 + 0.5) / w as f32;
                *out = quantize(f(x, y, s, t, self.get(x, y)));
            }
        });
        Frame { w, h, px }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaussian_keeps_flat_image_flat() {
        let f = Frame {
            w: 40,
            h: 30,
            px: vec![[100, 150, 200]; 1200],
        };
        for sigma in [1.0, 4.0, 20.0] {
            let b = gaussian(&f, sigma);
            for p in b {
                assert!((p[0] - 100.0 / 255.0).abs() < 1e-4);
                assert!((p[2] - 200.0 / 255.0).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn box_widths_are_odd() {
        for s in [7.0, 12.5, 40.0] {
            for w in boxes_for_gauss(s) {
                assert_eq!(w % 2, 1);
            }
        }
    }
}

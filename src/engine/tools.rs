//! Instagram's editing tools ("Adjust" tab), ported from the decrypted 7.1.0 shaders:
//! - `BasicAdjust`      fade, color tint, saturation, contrast, brightness, warmth, vignette
//! - `BlurredLumAdjust` sharpen, highlights, shadows
//! - `StarLight`        Lux (adaptive histogram equalization, CLAHE)
//! - `Laplacian`        Structure
//!
//! Where an input was generated in Java/native code we don't have (the shadow/highlight
//! `splines` texture, blur radii, the Lux CLAHE clip limit, the local-Laplacian detail map),
//! the value here is a documented approximation. Look for `APPROX:`.

use super::blur::gaussian;
use super::frame::Frame;
use super::glsl::*;
use super::lut::Lut;

/// Below this a tool counts as off. The GLSL compares against a `TOOL_ON_EPSILON` uniform.
pub const TOOL_ON_EPSILON: f32 = 0.004;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BasicParams {
    pub brightness: f32,  // -1..1
    pub contrast: f32,    // -1..1
    pub saturation: f32,  // -1..1
    pub temperature: f32, // -1..1 (Warmth)
    pub vignette: f32,    // 0..1
    pub fade: f32,        // 0..1
    pub tint_shadows_intensity: f32,
    pub tint_highlights_intensity: f32,
    pub tint_shadows_color: V3,
    pub tint_highlights_color: V3,
}

impl BasicParams {
    pub fn is_identity(&self) -> bool {
        [
            self.brightness,
            self.contrast,
            self.saturation,
            self.temperature,
            self.vignette,
            self.fade,
            self.tint_shadows_intensity,
            self.tint_highlights_intensity,
        ]
        .iter()
        .all(|v| v.abs() <= TOOL_ON_EPSILON)
    }
}

pub fn basic_adjust(src: &Frame, p: &BasicParams) -> Frame {
    src.map_pixels(|s, t, c| basic_adjust_px(s, t, c, p))
}

fn bow_rgb_channels(v: V3, mag: f32) -> V3 {
    let mut power = 1.0 + mag.abs();
    if mag < 0.0 {
        power = 1.0 / power;
    }
    [
        1.0 - (1.0 - v[0]).powf(power),
        1.0 - (1.0 - v[1]).powf(power),
        1.0 - (1.0 - v[2]).powf(power),
    ]
}

fn get_luma(c: V3) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn rgb_to_yuv(c: V3) -> V3 {
    let y = get_luma(c);
    [y, (1.0 / 1.772) * (c[2] - y), (1.0 / 1.402) * (c[0] - y)]
}

fn yuv_to_rgb(p: V3) -> V3 {
    let (y, u, v) = (p[0], p[1], p[2]);
    [
        1.402 * v + y,
        y - (0.299 * 1.402 / 0.587) * v - (0.114 * 1.772 / 0.587) * u,
        1.772 * u + y,
    ]
}

fn adjust_temperature(delta: f32, c: V3) -> V3 {
    let yuv_vec = if delta > 0.0 {
        [0.1765, -0.1255, 0.0902]
    } else {
        [-0.0588, -0.1569, 0.1255]
    };
    let mut yuv = rgb_to_yuv(c);
    let curve_scale = (yuv[0] * 3.14159).sin(); // a hump
    for i in 0..3 {
        yuv[i] += 0.375 * delta * curve_scale * yuv_vec[i];
    }
    yuv_to_rgb(yuv)
}

/// Strength in (-1, 1). Approaches a step function near ±1; negative gives an ease-out-in curve.
fn ease_in_out_sigmoid(v: f32, strength: f32) -> f32 {
    let t = 1.0 / (1.0 - strength);
    if v > 0.5 {
        1.0 - (2.0 - 2.0 * v).powf(t) * 0.5
    } else {
        (2.0 * v).powf(t) * 0.5
    }
}

fn soft_overlay_blend(a: V3, mag: f32) -> V3 {
    let e = 1.0 / (1.0 - mag);
    [a[0].powf(e), a[1].powf(e), a[2].powf(e)]
}

fn cubic(c: V3, k: [f32; 4]) -> V3 {
    let f = |x: f32| k[0] * x.powf(3.0) + k[1] * x.powf(2.0) + k[2] * x + k[3];
    [f(c[0]), f(c[1]), f(c[2])]
}

fn fade_adjust(c: V3, fade: f32) -> V3 {
    let faded = cubic(c, [-0.9772, 1.708, -0.1603, 0.2878]);
    add(mul(c, splat(1.0 - fade)), mul(faded, splat(fade)))
}

const TINT_CURVE: [f32; 4] = [-0.003671, 0.3842, 0.3764, 0.2515];

fn tint_shadows(c: V3, tint: V3, amount: f32) -> V3 {
    let raised = cubic(c, TINT_CURVE);
    let tinted = mix3v(c, raised, tint);
    clamp3(mix3(c, tinted, amount), 0.0, 1.0)
}

fn tint_highlights(c: V3, tint: V3, amount: f32) -> V3 {
    let inv = [1.0 - c[0], 1.0 - c[1], 1.0 - c[2]];
    let r = cubic(inv, TINT_CURVE);
    let lowered = [1.0 - r[0], 1.0 - r[1], 1.0 - r[2]];
    let tinted = mix3v(c, lowered, [1.0 - tint[0], 1.0 - tint[1], 1.0 - tint[2]]);
    clamp3(mix3(c, tinted, amount), 0.0, 1.0)
}

fn basic_adjust_px(s: f32, t: f32, mut texel: V3, p: &BasicParams) -> V3 {
    let on = |v: f32| v.abs() > TOOL_ON_EPSILON;
    if on(p.fade) {
        texel = fade_adjust(texel, p.fade * 0.9);
    }
    if on(p.tint_shadows_intensity) {
        texel = tint_shadows(texel, p.tint_shadows_color, p.tint_shadows_intensity * 2.0);
    }
    if on(p.tint_highlights_intensity) {
        texel = tint_highlights(
            texel,
            p.tint_highlights_color,
            p.tint_highlights_intensity * 2.0,
        );
    }
    let mut hsv = rgb_to_hsv(texel);
    if on(p.saturation) {
        hsv[1] = (hsv[1] * (1.0 + p.saturation)).clamp(0.0, 1.0);
    }
    texel = hsv_to_rgb(hsv);
    if on(p.contrast) {
        let strength = p.contrast * 0.5;
        let mut yuv = rgb_to_yuv(texel);
        yuv[0] = ease_in_out_sigmoid(yuv[0], strength);
        yuv[1] = ease_in_out_sigmoid(yuv[1] + 0.5, strength * 0.65) - 0.5;
        yuv[2] = ease_in_out_sigmoid(yuv[2] + 0.5, strength * 0.65) - 0.5;
        texel = yuv_to_rgb(yuv);
    }
    if on(p.brightness) {
        texel = bow_rgb_channels(clamp3(texel, 0.0, 1.0), p.brightness * 1.1);
    }
    if on(p.temperature) {
        texel = adjust_temperature(p.temperature, texel);
    }
    if on(p.vignette) {
        const MIDPOINT: f32 = 0.7;
        const FUZZINESS: f32 = 0.62;
        let rad_dist = ((s - 0.5).powi(2) + (t - 0.5).powi(2)).sqrt() / 0.5f32.sqrt();
        let mag = ease_in_out_sigmoid(rad_dist * MIDPOINT, FUZZINESS) * p.vignette * 0.645;
        texel = mix3(soft_overlay_blend(texel, mag), splat(0.0), mag * mag);
    }
    texel
}

// ---------------------------------------------------------------------------------------
// BlurredLumAdjust: sharpen, highlights, shadows
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LumParams {
    pub sharpen: f32,    // 0..1
    pub highlights: f32, // -1..1
    pub shadows: f32,    // -1..1
}

impl LumParams {
    pub fn is_identity(&self) -> bool {
        [self.sharpen, self.highlights, self.shadows]
            .iter()
            .all(|v| v.abs() <= TOOL_ON_EPSILON)
    }
}

/// APPROX: the `splines` texture is generated at runtime from control points we don't have.
/// Row 0 (sampled at v = 0.25) lifts shadows; row 1 (v = 0.75) crushes them.
/// Both are monotone cubic splines through hand-fitted points.
pub fn shadow_splines() -> Lut {
    let lift = [
        (0.0, 0.0),
        (0.12, 0.22),
        (0.3, 0.47),
        (0.6, 0.76),
        (1.0, 1.0),
    ];
    let crush = [
        (0.0, 0.0),
        (0.2, 0.09),
        (0.45, 0.32),
        (0.7, 0.62),
        (1.0, 1.0),
    ];
    let mut data = Vec::with_capacity(512);
    for pts in [&lift[..], &crush[..]] {
        for i in 0..256 {
            let v = monotone_cubic(pts, i as f32 / 255.0);
            data.push([v, v, v, 1.0]);
        }
    }
    Lut::from_rgba(256, 2, data)
}

/// Fritsch–Carlson monotone cubic interpolation.
fn monotone_cubic(pts: &[(f32, f32)], x: f32) -> f32 {
    let n = pts.len();
    let d: Vec<f32> = (0..n - 1)
        .map(|i| (pts[i + 1].1 - pts[i].1) / (pts[i + 1].0 - pts[i].0))
        .collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 {
            0.0
        } else {
            (d[i - 1] + d[i]) / 2.0
        };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let a = m[i] / d[i];
            let b = m[i + 1] / d[i];
            let h = a * a + b * b;
            if h > 9.0 {
                let tau = 3.0 / h.sqrt();
                m[i] = tau * a * d[i];
                m[i + 1] = tau * b * d[i];
            }
        }
    }
    let i = (0..n - 1).find(|&i| x <= pts[i + 1].0).unwrap_or(n - 2);
    let (x0, y0) = pts[i];
    let (x1, y1) = pts[i + 1];
    let hh = x1 - x0;
    let t = ((x - x0) / hh).clamp(0.0, 1.0);
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * y0
        + (t3 - 2.0 * t2 + t) * hh * m[i]
        + (-2.0 * t3 + 3.0 * t2) * y1
        + (t3 - t2) * hh * m[i + 1]
}

fn power_bow(v: f32, mag: f32) -> f32 {
    let mut power = 1.0 + mag.abs();
    if mag > 0.0 {
        power = 1.0 / power;
    }
    v.powf(power)
}

fn shadows_adjust(lum: f32, blurred: f32, amount: f32, splines: &Lut) -> f32 {
    let (dark, bright) = if amount > 0.0 {
        (splines.sample(lum, 0.25)[0], power_bow(lum, 0.1))
    } else {
        (splines.sample(lum, 0.75)[0], power_bow(lum, -0.1))
    };
    // GLSL computes a clamped `mixVal` but then mixes by the raw blurred luminance; kept as-is.
    let mixed = mix(dark, bright, blurred);
    mix(lum, mixed, amount.abs())
}

fn highlights_adjust(lum: f32, blurred: f32, amount: f32, splines: &Lut) -> f32 {
    let (bright, dark) = if amount < 0.0 {
        (
            1.0 - splines.sample(1.0 - lum, 0.25)[0],
            1.0 - power_bow(1.0 - lum, 0.1),
        )
    } else {
        (
            1.0 - splines.sample(1.0 - lum, 0.75)[0],
            1.0 - power_bow(1.0 - lum, -0.1),
        )
    };
    let mixed = mix(dark, bright, blurred);
    mix(lum, mixed, amount.abs())
}

pub fn blurred_lum_adjust(src: &Frame, p: &LumParams, splines: &Lut) -> Frame {
    // APPROX: blur radii of the `sharpenBlur` / `shadowsBlur` inputs, scaled to the image like the app's
    // fixed-size GL passes.
    let scale = src.w.max(src.h) as f32 / 1080.0;
    let sharpen_blur = gaussian(src, 1.2 * scale);
    let use_lum = p.highlights.abs() > TOOL_ON_EPSILON || p.shadows.abs() > TOOL_ON_EPSILON;
    let shadows_blur = if use_lum {
        gaussian(src, 12.0 * scale)
    } else {
        Vec::new()
    };
    let w = src.w;
    src.map_pixels_xy(|x, y, _s, _t, mut texel| {
        // sharpen: default 0.35 at input 0 (always on while this pass runs), 2.5 at input 1
        let blurred = sharpen_blur[y * w + x];
        let mag = mix(0.35, 2.5, p.sharpen);
        for c in 0..3 {
            texel[c] = (texel[c] + (texel[c] - blurred[c]) * mag).clamp(0.0, 1.0);
        }
        if use_lum {
            let blurred_lum = rgb_to_hsv(shadows_blur[y * w + x])[2];
            if p.highlights.abs() > TOOL_ON_EPSILON {
                for v in texel.iter_mut() {
                    *v = highlights_adjust(*v, blurred_lum, p.highlights, splines);
                }
            }
            if p.shadows.abs() > TOOL_ON_EPSILON {
                for v in texel.iter_mut() {
                    *v = shadows_adjust(*v, blurred_lum, p.shadows, splines);
                }
            }
        }
        texel
    })
}

// ---------------------------------------------------------------------------------------
// Structure (Laplacian)
// ---------------------------------------------------------------------------------------

/// GLSL: `texel = mix(texel, clamp(texel + (laplacianDiff - 0.5), 0, 1), u_strength)`.
/// APPROX: the app computes `localLaplacian` natively. We use a band-pass detail layer
/// (image minus a medium blur) passed through a local-Laplacian-style remapping curve:
/// small details are boosted, large edges roll off so they don't halo.
pub fn structure(src: &Frame, strength: f32) -> Frame {
    const GAIN: f32 = 2.2;
    const EDGE: f32 = 0.06; // detail amplitude where the boost starts rolling off
    let scale = src.w.max(src.h) as f32 / 1080.0;
    let blurred = gaussian(src, 6.0 * scale);
    let w = src.w;
    src.map_pixels_xy(|x, y, _s, _t, texel| {
        let b = blurred[y * w + x];
        let mut sum = [0.0; 3];
        for c in 0..3 {
            let d = texel[c] - b[c];
            let remapped = GAIN * d * EDGE / (EDGE + d.abs());
            sum[c] = (texel[c] + remapped).clamp(0.0, 1.0);
        }
        mix3(texel, sum, strength)
    })
}

// ---------------------------------------------------------------------------------------
// Lux (StarLight): contrast-limited adaptive histogram equalization on HSV value
// ---------------------------------------------------------------------------------------

/// Build the 256×16 `cdf` texture: one row per 4×4 tile (row index = tileY*4 + tileX, tileY counted
/// from the bottom like `staticTexCoord`), r = CDF, b = CDF minimum.
pub fn lux_cdf(src: &Frame) -> Lut {
    // APPROX: clip limit for the contrast limiting (the native code isn't available).
    const CLIP: f32 = 3.0;
    let mut hist = vec![[0u32; 256]; 16];
    for y in 0..src.h {
        let t = 1.0 - (y as f32 + 0.5) / src.h as f32;
        let ty = ((t * 4.0) as usize).min(3);
        for x in 0..src.w {
            let s = (x as f32 + 0.5) / src.w as f32;
            let tx = ((s * 4.0) as usize).min(3);
            let p = src.px[y * src.w + x];
            let v = p[0].max(p[1]).max(p[2]);
            hist[ty * 4 + tx][v as usize] += 1;
        }
    }
    let mut data = Vec::with_capacity(256 * 16);
    for h in &hist {
        let total: u32 = h.iter().sum();
        let mut hf: Vec<f32> = h.iter().map(|&c| c as f32).collect();
        if total > 0 {
            let limit = CLIP * total as f32 / 256.0;
            let excess: f32 = hf.iter().map(|&c| (c - limit).max(0.0)).sum();
            for c in hf.iter_mut() {
                *c = c.min(limit) + excess / 256.0;
            }
        }
        let sum: f32 = hf.iter().sum::<f32>().max(1.0);
        let mut acc = 0.0;
        let mut cdf = [0.0f32; 256];
        for (i, c) in hf.iter().enumerate() {
            acc += c;
            cdf[i] = acc / sum;
        }
        let cdf_min = cdf.iter().copied().find(|&v| v > 0.0).unwrap_or(0.0);
        for v in cdf {
            data.push([v, 0.0, cdf_min, 1.0]);
        }
    }
    Lut::from_rgba(256, 16, data)
}

fn clahe_2d(cdf: &Lut, s: f32, t: f32, brightness: f32) -> f32 {
    const X_HALF_PIX: f32 = 0.001953125;
    const Y_HALF_PIX: f32 = 0.03125;
    let b = brightness + X_HALF_PIX;
    let tc = |v: f32| (v.clamp(0.125, 1.0 - 0.125001) - 0.125) * (3.0 / (1.0 - 0.125 * 2.0));
    let (cx, cy) = (tc(s), tc(t));
    let (wx, wy) = (fract(cx), fract(cy));
    let (fx, fy) = (cx.floor(), cy.floor());
    let row = |yy: f32, xx: f32| (yy * 4.0 + xx) / 16.0 + Y_HALF_PIX;
    let c = |r: f32| {
        let v = cdf.sample(b, r);
        (v[0] - v[2]) / (1.0 - v[2])
    };
    let c1 = c(row(fy, fx));
    let c2 = c(row(fy, fx + 1.0));
    let c3 = c(row(fy + 1.0, fx));
    let c4 = c(row(fy + 1.0, fx + 1.0));
    mix(mix(c1, c2, wx), mix(c3, c4, wx), wy)
}

pub fn lux(src: &Frame, strength: f32) -> Frame {
    let cdf = lux_cdf(src);
    src.map_pixels(|s, t, texel| {
        let mut hsv = rgb_to_hsv(texel);
        hsv[2] = clahe_2d(&cdf, s, t, hsv[2]);
        hsv[1] = (hsv[1] * 1.2).min(1.0);
        mix3(texel, hsv_to_rgb(hsv), strength)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_frame() -> Frame {
        let px = (0..64 * 48)
            .map(|i| [(i % 256) as u8, (i * 7 % 256) as u8, (i * 13 % 256) as u8])
            .collect();
        Frame { w: 64, h: 48, px }
    }

    #[test]
    fn zeroed_basic_adjust_is_identity() {
        let f = test_frame();
        let p = BasicParams {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            vignette: 0.0,
            fade: 0.0,
            tint_shadows_intensity: 0.0,
            tint_highlights_intensity: 0.0,
            tint_shadows_color: [0.0; 3],
            tint_highlights_color: [0.0; 3],
        };
        let out = basic_adjust(&f, &p);
        for (a, b) in f.px.iter().zip(&out.px) {
            for c in 0..3 {
                assert!((a[c] as i32 - b[c] as i32).abs() <= 1, "{a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn splines_are_monotone_and_pinned() {
        let l = shadow_splines();
        for row in [0.25, 0.75] {
            let mut prev = -1.0;
            for i in 0..256 {
                let v = l.sample((i as f32 + 0.5) / 256.0, row)[0];
                assert!(v >= prev - 1e-6);
                prev = v;
            }
            assert!(l.sample(0.0, row)[0].abs() < 1e-6);
            assert!((l.sample(1.0, row)[0] - 1.0).abs() < 1e-6);
        }
    }
}

use image::{DynamicImage, RgbImage};
use rayon::prelude::*;

/// An 8-bit RGB image, the CPU equivalent of a GL `RGBA8` framebuffer.
/// Every render pass reads one `Frame` and writes a new one, quantizing to 8 bits
/// between passes exactly like the GPU pipeline did.
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 3]>,
}

impl Frame {
    pub fn from_image(img: &DynamicImage) -> Self {
        let rgb = img.to_rgb8();
        let (w, h) = (rgb.width() as usize, rgb.height() as usize);
        let px = rgb.pixels().map(|p| p.0).collect();
        Frame { w, h, px }
    }

    pub fn to_rgb_image(&self) -> RgbImage {
        let raw: Vec<u8> = self.px.iter().flatten().copied().collect();
        RgbImage::from_raw(self.w as u32, self.h as u32, raw).expect("frame size")
    }

    /// Downscale so the long edge is at most `max_edge` (no-op if already smaller).
    pub fn fit_within(&self, max_edge: usize) -> Frame {
        let long = self.w.max(self.h);
        if long <= max_edge {
            return self.clone();
        }
        let scale = max_edge as f32 / long as f32;
        let nw = ((self.w as f32 * scale).round() as u32).max(1);
        let nh = ((self.h as f32 * scale).round() as u32).max(1);
        let img = DynamicImage::ImageRgb8(self.to_rgb_image());
        Frame::from_image(&img.resize_exact(nw, nh, image::imageops::FilterType::CatmullRom))
    }

    /// Centered square crop resized to `size`, used for the filter thumbnails.
    pub fn square_thumbnail(&self, size: u32) -> Frame {
        let side = self.w.min(self.h) as u32;
        let x = (self.w as u32 - side) / 2;
        let y = (self.h as u32 - side) / 2;
        let img = DynamicImage::ImageRgb8(self.to_rgb_image()).crop_imm(x, y, side, side);
        Frame::from_image(&img.resize_exact(size, size, image::imageops::FilterType::Triangle))
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> [f32; 3] {
        let p = self.px[y * self.w + x];
        [
            p[0] as f32 / 255.0,
            p[1] as f32 / 255.0,
            p[2] as f32 / 255.0,
        ]
    }

    /// GL_LINEAR + CLAMP_TO_EDGE sample at a fractional *pixel* position
    /// (pixel centers sit at integer + 0.5).
    #[inline]
    pub fn sample_px(&self, fx: f32, fy: f32) -> [f32; 3] {
        let x = fx - 0.5;
        let y = fy - 0.5;
        let x0f = x.floor();
        let y0f = y.floor();
        let tx = x - x0f;
        let ty = y - y0f;
        let cx = |i: f32| (i as isize).clamp(0, self.w as isize - 1) as usize;
        let cy = |i: f32| (i as isize).clamp(0, self.h as isize - 1) as usize;
        let (x0, x1, y0, y1) = (cx(x0f), cx(x0f + 1.0), cy(y0f), cy(y0f + 1.0));
        let a = self.get(x0, y0);
        let b = self.get(x1, y0);
        let c = self.get(x0, y1);
        let d = self.get(x1, y1);
        let mut out = [0.0; 3];
        for i in 0..3 {
            let top = a[i] + (b[i] - a[i]) * tx;
            let bot = c[i] + (d[i] - c[i]) * tx;
            out[i] = top + (bot - top) * ty;
        }
        out
    }

    /// Run a per-pixel shader. `f(s, t, rgb)` receives GL-style `staticTexCoord`
    /// (s to the right, **t up from the bottom edge**) and the pixel color in 0..1.
    pub fn map_pixels<F>(&self, f: F) -> Frame
    where
        F: Fn(f32, f32, [f32; 3]) -> [f32; 3] + Sync,
    {
        let (w, h) = (self.w, self.h);
        let mut px = vec![[0u8; 3]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let t = 1.0 - (y as f32 + 0.5) / h as f32;
            for (x, out) in row.iter_mut().enumerate() {
                let s = (x as f32 + 0.5) / w as f32;
                *out = quantize(f(s, t, self.get(x, y)));
            }
        });
        Frame { w, h, px }
    }
}

/// Clamp and round to 8 bits, like writing `gl_FragColor` to an RGBA8 target.
#[inline]
pub fn quantize(c: [f32; 3]) -> [u8; 3] {
    let q = |v: f32| {
        if v.is_nan() {
            0
        } else {
            (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
        }
    };
    [q(c[0]), q(c[1]), q(c[2])]
}

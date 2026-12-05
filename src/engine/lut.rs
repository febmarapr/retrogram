use image::DynamicImage;

/// A lookup texture (curve map, blend map, 3D color cube, overlay, border…),
/// sampled the same way OpenGL ES samples a `GL_LINEAR`, `GL_CLAMP_TO_EDGE` texture.
///
/// Texture row 0 (the first row of the PNG) is at `v = 0`, matching how
/// Android's `GLUtils.texImage2D` uploads bitmaps.
pub struct Lut {
    pub w: usize,
    pub h: usize,
    data: Vec<[f32; 4]>,
}

impl Lut {
    pub fn from_image(img: &DynamicImage) -> Self {
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        let data = rgba
            .pixels()
            .map(|p| {
                let [r, g, b, a] = p.0;
                [
                    r as f32 / 255.0,
                    g as f32 / 255.0,
                    b as f32 / 255.0,
                    a as f32 / 255.0,
                ]
            })
            .collect();
        Lut { w, h, data }
    }

    /// Build a texture from raw RGBA floats (used for generated textures).
    pub fn from_rgba(w: usize, h: usize, data: Vec<[f32; 4]>) -> Self {
        assert_eq!(data.len(), w * h);
        Lut { w, h, data }
    }

    /// `texture2D(tex, vec2(u, v))`.
    #[inline]
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = u * self.w as f32 - 0.5;
        let y = v * self.h as f32 - 0.5;
        let x0f = x.floor();
        let y0f = y.floor();
        let tx = x - x0f;
        let ty = y - y0f;
        let cx = |i: f32| (i as isize).clamp(0, self.w as isize - 1) as usize;
        let cy = |i: f32| (i as isize).clamp(0, self.h as isize - 1) as usize;
        let (x0, x1, y0, y1) = (cx(x0f), cx(x0f + 1.0), cy(y0f), cy(y0f + 1.0));
        let a = self.data[y0 * self.w + x0];
        let b = self.data[y0 * self.w + x1];
        let c = self.data[y1 * self.w + x0];
        let d = self.data[y1 * self.w + x1];
        let mut out = [0.0; 4];
        for i in 0..4 {
            let top = a[i] + (b[i] - a[i]) * tx;
            let bot = c[i] + (d[i] - c[i]) * tx;
            out[i] = top + (bot - top) * ty;
        }
        out
    }

    #[inline]
    pub fn rgb(&self, u: f32, v: f32) -> [f32; 3] {
        let s = self.sample(u, v);
        [s[0], s[1], s[2]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp() -> Lut {
        // 256x1 identity curve.
        let data = (0..256).map(|i| {
            let v = i as f32 / 255.0;
            [v, v, v, 1.0]
        });
        Lut::from_rgba(256, 1, data.collect())
    }

    #[test]
    fn samples_texel_centers_exactly() {
        let l = ramp();
        let v = l.sample((10.0 + 0.5) / 256.0, 0.5)[0];
        assert!((v - 10.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn clamps_to_edge() {
        let l = ramp();
        assert_eq!(l.sample(-3.0, 0.5)[0], 0.0);
        assert_eq!(l.sample(7.0, 0.5)[0], 1.0);
    }
}

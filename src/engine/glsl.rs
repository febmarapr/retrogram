//! GLSL built-ins and Instagram's shader preprocessor macros.
//!
//! The macros were plaintext in `libglcommon.so` (`FilterPreprocessor`):
//! ```text
//! OVERLAY_1D($1,$2)        vec3(texture2D($2, vec2($1.r, 0.5)).r, texture2D($2, vec2($1.g, 0.5)).g, texture2D($2, vec2($1.b, 0.5)).b)
//! OVERLAY_RGB($1,$2)       vec3(texture2D($2, vec2($1.r, .16666)).r, texture2D($2, vec2($1.g, .5)).g, texture2D($2, vec2($1.b, .83333)).b)
//! OVERLAY_2D_SAMPLE($1,$2,$3) vec3(texture2D($3, vec2($2.r, $1.r)).r, texture2D($3, vec2($2.g, $1.g)).g, texture2D($3, vec2($2.b, $1.b)).b)
//! OVERLAY_2D($1,$2,$3)     vec3(texture2D($3, vec2($2, $1.r)).r, texture2D($3, vec2($2, $1.g)).g, texture2D($3, vec2($2, $1.b)).b)
//! ```

use super::lut::Lut;

pub type V3 = [f32; 3];

#[inline]
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

#[inline]
pub fn mix3(a: V3, b: V3, t: f32) -> V3 {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

#[inline]
pub fn mix3v(a: V3, b: V3, t: V3) -> V3 {
    [
        mix(a[0], b[0], t[0]),
        mix(a[1], b[1], t[1]),
        mix(a[2], b[2], t[2]),
    ]
}

#[inline]
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn mul(a: V3, b: V3) -> V3 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

#[inline]
pub fn splat(v: f32) -> V3 {
    [v, v, v]
}

#[inline]
pub fn clamp3(a: V3, lo: f32, hi: f32) -> V3 {
    [a[0].clamp(lo, hi), a[1].clamp(lo, hi), a[2].clamp(lo, hi)]
}

#[inline]
pub fn fract(x: f32) -> f32 {
    x - x.floor()
}

#[inline]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// GLSL `mat3(a0..a8) * v`. GLSL matrices are column-major.
#[inline]
pub fn mat3_mul(m: &[f32; 9], v: V3) -> V3 {
    [
        m[0] * v[0] + m[3] * v[1] + m[6] * v[2],
        m[1] * v[0] + m[4] * v[1] + m[7] * v[2],
        m[2] * v[0] + m[5] * v[1] + m[8] * v[2],
    ]
}

/// `vec2 tc = (2.0 * staticTexCoord) - 1.0; dot(tc, tc)`, the squared radial distance used by vignettes.
#[inline]
pub fn radial_d(s: f32, t: f32) -> f32 {
    let x = 2.0 * s - 1.0;
    let y = 2.0 * t - 1.0;
    x * x + y * y
}

#[inline]
pub fn overlay_1d(c: V3, map: &Lut) -> V3 {
    [
        map.sample(c[0], 0.5)[0],
        map.sample(c[1], 0.5)[1],
        map.sample(c[2], 0.5)[2],
    ]
}

#[inline]
pub fn overlay_rgb(c: V3, map: &Lut) -> V3 {
    [
        map.sample(c[0], 0.16666)[0],
        map.sample(c[1], 0.5)[1],
        map.sample(c[2], 0.83333)[2],
    ]
}

/// `OVERLAY_2D_SAMPLE(base, blend, map)`: x = blend channel, y = base channel.
#[inline]
pub fn overlay_2d_sample(base: V3, blend: V3, map: &Lut) -> V3 {
    [
        map.sample(blend[0], base[0])[0],
        map.sample(blend[1], base[1])[1],
        map.sample(blend[2], base[2])[2],
    ]
}

/// `OVERLAY_2D(base, scalar, map)`: x = scalar (usually radial distance), y = base channel.
#[inline]
pub fn overlay_2d(base: V3, d: f32, map: &Lut) -> V3 {
    [
        map.sample(d, base[0])[0],
        map.sample(d, base[1])[1],
        map.sample(d, base[2])[2],
    ]
}

/// `ColorMapShared::ig_texture3D`: a 33³ color cube stored as 33 slices of 33×33 stacked vertically (33×1089 PNG).
#[inline]
pub fn texture3d(map: &Lut, c: V3) -> V3 {
    const SIZE: f32 = 33.0;
    let slice_size = 1.0 / SIZE;
    let slice_pixel_size = slice_size / SIZE;
    let slice_inner_size = slice_pixel_size * (SIZE - 1.0);
    let x_offset = 0.5 * slice_size + c[0] * (1.0 - slice_size);
    let y_offset = 0.5 * slice_pixel_size + c[1] * slice_inner_size;
    let z_offset = c[2] * (SIZE - 1.0);
    let z0 = z_offset.floor();
    let z1 = z0 + 1.0;
    let s0 = y_offset + z0 * slice_size;
    let s1 = y_offset + z1 * slice_size;
    let a = map.rgb(x_offset, s0);
    let b = map.rgb(x_offset, s1);
    mix3(a, b, z_offset - z0)
}

/// `BlendOverlayShared::blend`: per-channel overlay blend mode.
#[inline]
pub fn blend_overlay(base: V3, blend: V3) -> V3 {
    let f = |b: f32, l: f32| {
        if b < 0.5 {
            2.0 * b * l
        } else {
            1.0 - 2.0 * (1.0 - b) * (1.0 - l)
        }
    };
    [
        f(base[0], blend[0]),
        f(base[1], blend[1]),
        f(base[2], blend[2]),
    ]
}

/// The shared film-grain noise:
/// ```glsl
/// float x = floor(staticTexCoord.x * DEFAULT_UPLOAD_SIZE) / DEFAULT_UPLOAD_SIZE;  // 640
/// float noise = rand(vec2(x, y));  // fract(sin(dot(co, vec2(12.9898, 78.233))) * 43758.5453)
/// noise = (((noise * amp) - amp/2) / 256.0);
/// ```
#[inline]
pub fn grain(s: f32, t: f32, amp: f32) -> f32 {
    const UPLOAD: f32 = 640.0;
    let x = (s * UPLOAD).floor() / UPLOAD;
    let y = (t * UPLOAD).floor() / UPLOAD;
    let r = fract((x * 12.9898 + y * 78.233).sin() * 43758.5453);
    (r * amp - amp / 2.0) / 256.0
}

pub fn rgb_to_hsv(c: V3) -> V3 {
    // vec4 K = vec4(0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0);
    let k = [0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0];
    let p = if c[1] < c[2] {
        [c[2], c[1], k[3], k[2]]
    } else {
        [c[1], c[2], k[0], k[1]]
    };
    let q = if c[0] < p[0] {
        [p[0], p[1], p[3], c[0]]
    } else {
        [c[0], p[1], p[2], p[0]]
    };
    let d = q[0] - q[3].min(q[1]);
    let e = 1.0e-10;
    [
        (q[2] + (q[3] - q[1]) / (6.0 * d + e)).abs(),
        d / (q[0] + e),
        q[0],
    ]
}

pub fn hsv_to_rgb(c: V3) -> V3 {
    let k = [1.0, 2.0 / 3.0, 1.0 / 3.0, 3.0];
    let p = |o: f32| (fract(c[0] + o) * 6.0 - k[3]).abs();
    let ch = |o: f32| c[2] * mix(k[0], (p(o) - k[0]).clamp(0.0, 1.0), c[1]);
    [ch(k[0]), ch(k[1]), ch(k[2])]
}

/// Ginza's `rgbToHsl` (H, S, L in 0..1), ported verbatim including its epsilon.
pub fn rgb_to_hsl(c: V3) -> V3 {
    const EPS: f32 = 0.0001;
    let [r, g, b] = c;
    let min_v = r.min(g).min(b);
    let max_v = r.max(g).max(b);
    let delta = max_v - min_v;
    let l = (max_v + min_v) * 0.5;
    if delta < EPS {
        return [0.0, 0.0, l];
    }
    let s = if l < 0.5 {
        delta / (max_v + min_v)
    } else {
        delta / (2.0 - max_v - min_v)
    };
    let del = |v: f32| (((max_v - v) / 6.0) + (delta / 2.0)) / delta;
    let (dr, dg, db) = (del(r), del(g), del(b));
    // GLSL leaves H uninitialized if no branch matches; with max_v taken from r/g/b one always does.
    let mut h = if r == max_v {
        db - dg
    } else if g == max_v {
        0.3333333333333333 + dr - db
    } else {
        0.6666666666666666 + dg - dr
    };
    if h < 0.0 {
        h += 1.0;
    }
    if h > 1.0 {
        h -= 1.0;
    }
    [h, s, l]
}

fn hsl_hue_conversion(v1: f32, v2: f32, mut vh: f32) -> f32 {
    if vh < 0.0 {
        vh += 1.0;
    }
    if vh > 1.0 {
        vh -= 1.0;
    }
    if 6.0 * vh < 1.0 {
        return v1 + (v2 - v1) * 6.0 * vh;
    }
    if 2.0 * vh < 1.0 {
        return v2;
    }
    if 3.0 * vh < 2.0 {
        return v1 + (v2 - v1) * (0.6666666666666666 - vh) * 6.0;
    }
    v1
}

/// Ginza's `hslToRgb`.
pub fn hsl_to_rgb(c: V3) -> V3 {
    let [h, s, l] = c;
    if s == 0.0 {
        return [l, l, l];
    }
    let var2 = if l < 0.5 {
        l * (1.0 + s)
    } else {
        (l + s) - (s * l)
    };
    let var1 = 2.0 * l - var2;
    [
        hsl_hue_conversion(var1, var2, h + 0.3333333333333333),
        hsl_hue_conversion(var1, var2, h),
        hsl_hue_conversion(var1, var2, h - 0.3333333333333333),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn hsl_roundtrip() {
        for c in [
            [0.2, 0.5, 0.9],
            [0.9, 0.1, 0.3],
            [0.5, 0.5, 0.5],
            [0.0, 1.0, 0.0],
        ] {
            let back = hsl_to_rgb(rgb_to_hsl(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-4, "{c:?} -> {back:?}");
            }
        }
    }

    use super::*;

    #[test]
    fn hsv_roundtrip() {
        for c in [
            [0.2, 0.5, 0.9],
            [0.9, 0.1, 0.3],
            [0.5, 0.5, 0.5],
            [0.0, 1.0, 0.0],
        ] {
            let back = hsv_to_rgb(rgb_to_hsv(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-4, "{c:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn identity_cube_is_identity() {
        // Build an identity 33x1089 cube: x = r, y-in-slice = g, slice = b.
        let mut data = Vec::with_capacity(33 * 1089);
        for b in 0..33 {
            for g in 0..33 {
                for r in 0..33 {
                    data.push([r as f32 / 32.0, g as f32 / 32.0, b as f32 / 32.0, 1.0]);
                }
            }
        }
        let lut = Lut::from_rgba(33, 1089, data);
        let c = [0.31, 0.77, 0.52];
        let o = texture3d(&lut, c);
        for i in 0..3 {
            assert!((o[i] - c[i]).abs() < 1e-4, "{o:?}");
        }
    }
}

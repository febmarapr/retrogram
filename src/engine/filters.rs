//! The 27 classic Instagram photo filters (+ Normal), ported from the decrypted
//! GLSL in Instagram 7.1.0 (`libscrambler.so`). The shader for each filter is in
//! `extracted/shaders/<Name>.glsl` once the extractor has run.
//!
//! Every filter shader shares the same `main()`:
//! ```glsl
//! gl_FragColor = color * (1.0 - u_filterStrength) + filter(color) * u_filterStrength;
//! ```
//! `VIDEO_MODE` is always false here (photo mode), and the `LOW_END` device fix is a no-op.

use super::frame::Frame;
use super::glsl::*;
use super::lut::Lut;
use crate::assets::Assets;
use anyhow::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterId {
    Normal,
    Lark,
    Reyes,
    Juno,
    Slumber,
    Crema,
    Ludwig,
    Aden,
    Perpetua,
    Amaro,
    Mayfair,
    Rise,
    Hudson,
    Valencia,
    XPro2,
    Sierra,
    Willow,
    LoFi,
    Earlybird,
    Brannan,
    Inkwell,
    Hefe,
    Nashville,
    Sutro,
    Toaster,
    Walden,
    Nineteen77,
    Kelvin,
}

impl FilterId {
    /// Filter tray order of the 2015 Android app.
    pub const ALL: [FilterId; 28] = [
        FilterId::Normal,
        FilterId::Lark,
        FilterId::Reyes,
        FilterId::Juno,
        FilterId::Slumber,
        FilterId::Crema,
        FilterId::Ludwig,
        FilterId::Aden,
        FilterId::Perpetua,
        FilterId::Amaro,
        FilterId::Mayfair,
        FilterId::Rise,
        FilterId::Hudson,
        FilterId::Valencia,
        FilterId::XPro2,
        FilterId::Sierra,
        FilterId::Willow,
        FilterId::LoFi,
        FilterId::Earlybird,
        FilterId::Brannan,
        FilterId::Inkwell,
        FilterId::Hefe,
        FilterId::Nashville,
        FilterId::Sutro,
        FilterId::Toaster,
        FilterId::Walden,
        FilterId::Nineteen77,
        FilterId::Kelvin,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FilterId::Normal => "Normal",
            FilterId::Lark => "Lark",
            FilterId::Reyes => "Reyes",
            FilterId::Juno => "Juno",
            FilterId::Slumber => "Slumber",
            FilterId::Crema => "Crema",
            FilterId::Ludwig => "Ludwig",
            FilterId::Aden => "Aden",
            FilterId::Perpetua => "Perpetua",
            FilterId::Amaro => "Amaro",
            FilterId::Mayfair => "Mayfair",
            FilterId::Rise => "Rise",
            FilterId::Hudson => "Hudson",
            FilterId::Valencia => "Valencia",
            FilterId::XPro2 => "X-Pro II",
            FilterId::Sierra => "Sierra",
            FilterId::Willow => "Willow",
            FilterId::LoFi => "Lo-Fi",
            FilterId::Earlybird => "Earlybird",
            FilterId::Brannan => "Brannan",
            FilterId::Inkwell => "Inkwell",
            FilterId::Hefe => "Hefe",
            FilterId::Nashville => "Nashville",
            FilterId::Sutro => "Sutro",
            FilterId::Toaster => "Toaster",
            FilterId::Walden => "Walden",
            FilterId::Nineteen77 => "1977",
            FilterId::Kelvin => "Kelvin",
        }
    }

    /// The frame drawn when "border" is enabled. Filters without their own frame use the shared black one.
    /// Willow draws its border inside the shader, so it has none here.
    pub fn border_texture(self) -> Option<&'static str> {
        Some(match self {
            FilterId::Normal | FilterId::Willow => return None,
            FilterId::Brannan => "brannan/border.png",
            FilterId::Earlybird => "earlybird/border.png",
            FilterId::Hudson => "hudson/border.png",
            FilterId::LoFi => "lo_fi/border.png",
            FilterId::Kelvin => "lord_kelvin/border.png",
            FilterId::Mayfair => "mayfair/border.png",
            FilterId::Nashville => "nashville/border.png",
            FilterId::Sierra => "sierra/border.png",
            FilterId::XPro2 => "x_pro2/border.png",
            _ => "shared/border_black.png",
        })
    }
}

/// Apply a filter at `strength` (0..1) to the whole frame.
pub fn apply(id: FilterId, a: &Assets, src: &Frame, strength: f32) -> Result<Frame> {
    if id == FilterId::Normal || strength <= 0.0 {
        return Ok(src.clone());
    }
    let k = strength.min(1.0);
    macro_rules! run {
        ($f:expr) => {{
            let f = shader($f);
            Ok(src.map_pixels(|s, t, c| mix3(c, f(s, t, c), k)))
        }};
    }
    match id {
        FilterId::Normal => unreachable!(),

        // --- 3D color cube filters (ColorMapShared) ---------------------------------
        FilterId::Aden | FilterId::Crema | FilterId::Juno | FilterId::Lark | FilterId::Reyes => {
            let map = a.get(&format!("{}/map.png", id.name().to_lowercase()))?;
            run!(move |_s, _t, c| texture3d(map, c))
        }
        FilterId::Ludwig => {
            let map = a.get("ludwig/map.png")?;
            run!(move |_s, t, c| bottom_fill(texture3d(map, c), t, 0.20))
        }
        FilterId::Slumber => {
            let map = a.get("slumber/map.png")?;
            run!(move |_s, t: f32, c| bottom_fill(texture3d(map, c), t.clamp(0.0, 1.0), 0.3))
        }
        FilterId::Perpetua => {
            let map = a.get("perpetua/map.png")?;
            let overlay = a.get("perpetua/overlay_map.png")?;
            run!(move |s, t, c| {
                let texel = texture3d(map, c);
                // Unlike iOS, flip the y component of staticTextCoord
                let grain = overlay.rgb(s, 1.0 - t);
                mix3(texel, blend_overlay(texel, grain), 0.35)
            })
        }

        // --- Classic filters ---------------------------------------------------------
        FilterId::Amaro => blackboard_filter(a, src, k, "amaro/map.png", "amaro/overlay_map.png"),
        FilterId::Rise => blackboard_filter(a, src, k, "rise/map.png", "shared/overlay_map.png"),

        FilterId::Brannan => {
            let map = a.get("brannan/map.png")?;
            let luma_map = a.get("brannan/luma_map.png")?;
            let screen = a.get("brannan/screen_map.png")?;
            let blowout = a.get("brannan/blowout_map.png")?;
            let contrast = a.get("brannan/contrast_map.png")?;
            const SAT: [f32; 9] = [
                1.105150, -0.044850, -0.046000, -0.088050, 1.061950, -0.089200, -0.017100,
                -0.017100, 1.132900,
            ];
            const LUMA: V3 = [0.3, 0.59, 0.11];
            run!(move |s, t, c| {
                let mut texel = overlay_1d(c, map);
                texel = mat3_mul(&SAT, texel);
                let d = radial_d(s, t);
                let sampled = overlay_1d(texel, blowout);
                let value = smoothstep(0.0, 1.0, d);
                texel = mix3(sampled, texel, value);
                texel = overlay_1d(texel, contrast);
                texel = mix3(luma_map.rgb(dot(texel, LUMA), 0.5), texel, 0.5);
                overlay_1d(texel, screen)
            })
        }

        FilterId::Earlybird => {
            let map = a.get("earlybird/earlybird_map.png")?;
            let curves = a.get("earlybird/curves_map.png")?;
            let vignette = a.get("shared/vignette_map_plus_darker.png")?;
            let overlay = a.get("earlybird/overlay_map.png")?;
            let blowout = a.get("earlybird/blowout_map.png")?;
            const SAT: [f32; 9] = [
                1.210300, -0.089700, -0.091000, -0.176100, 1.123900, -0.177400, -0.034200,
                -0.034200, 1.265800,
            ];
            const DESAT: V3 = [0.3, 0.59, 0.11];
            run!(move |s, t: f32, c| {
                // Flip the y-coordinate of statictexCoord to match iOS
                let t_inv = 1.0 - t;
                let mut texel = overlay_1d(c, curves);
                let result = overlay.rgb(dot(DESAT, texel), 0.5);
                texel = mat3_mul(&SAT, mix3(texel, result, 0.5));
                let d = radial_d(s, t_inv);
                let sampled = overlay_1d(texel, vignette);
                let value = smoothstep(0.0, 1.25, d.powf(1.35) / 1.65);
                texel = mix3(texel, sampled, value);
                let sampled = overlay_1d(texel, blowout);
                texel = mix3(sampled, texel, value);
                overlay_1d(texel, map)
            })
        }

        FilterId::Hefe => {
            let map = a.get("hefe/map.png")?;
            let metal = a.get("hefe/metal.png")?;
            let edge_burn = a.get("shared/edge_burn.png")?;
            let gradient = a.get("hefe/gradient_map.png")?;
            let soft_light = a.get("hefe/soft_light_map.png")?;
            run!(move |s, t, c| {
                let mut texel = mul(c, edge_burn.rgb(s, t));
                texel = overlay_rgb(texel, map);
                let grad = gradient.rgb(dot([0.30, 0.59, 0.11], texel), 0.5);
                let fin = overlay_2d_sample(texel, grad, soft_light);
                overlay_2d_sample(fin, metal.rgb(s, t), soft_light)
            })
        }

        FilterId::Hudson => {
            let map = a.get("hudson/map.png")?;
            let blowout = a.get("hudson/blowout.png")?;
            let overlay = a.get("shared/overlay_map.png")?;
            run!(move |s, t, c| {
                let texel = overlay_2d_sample(c, blowout.rgb(s, t), overlay);
                overlay_rgb(texel, map)
            })
        }

        FilterId::Inkwell => {
            let map = a.get("inkwell/map.png")?;
            run!(move |_s, _t, c| splat(map.sample(dot([0.3, 0.6, 0.1], c), 0.16666)[0]))
        }

        FilterId::LoFi => {
            let map = a.get("lo_fi/map.png")?;
            let vignette = a.get("lo_fi/vignette_map.png")?;
            run!(move |s, t, c| overlay_2d(overlay_rgb(c, map), radial_d(s, t), vignette))
        }

        FilterId::Kelvin => {
            let map = a.get("lord_kelvin/map.png")?;
            run!(move |_s, _t, c| overlay_1d(c, map))
        }

        FilterId::Mayfair => {
            let map = a.get("mayfair/colorGradient.png")?;
            let glow = a.get("mayfair/glowField.png")?;
            let overlay = a.get("mayfair/overlayMap100.png")?;
            let color_overlay = a.get("mayfair/colorOverlay.png")?;
            run!(move |s, t, c| {
                // saturation
                let luma = dot(c, [0.2125, 0.7154, 0.0721]);
                let mut texel = mix3(splat(luma), c, 1.2);
                // curves
                texel = overlay_1d(texel, map);
                // glow with noise
                let n = grain(s, t, 10.0);
                let g = add(glow.rgb(s, t), splat(n));
                texel = overlay_2d_sample(texel, g, overlay);
                // color
                overlay_1d(texel, color_overlay)
            })
        }

        FilterId::Nashville => {
            let map = a.get("nashville/map.png")?;
            run!(move |_s, _t, c| overlay_rgb(c, map))
        }

        FilterId::Nineteen77 => {
            let map = a.get("1977/map.png")?;
            let screen = a.get("1977/screen_map.png")?;
            run!(move |_s, _t, c| overlay_1d(overlay_1d(c, screen), map))
        }

        FilterId::Sierra => {
            let map = a.get("sierra/map.png")?;
            let smoke = a.get("sierra/smoke.png")?;
            let vignette = a.get("sierra/vignette.png")?;
            let overlay = a.get("shared/overlay_map.png")?;
            let soft_light = a.get("sierra/soft_light.png")?;
            run!(move |s, t, c| {
                let v = add(vignette.rgb(s, t), splat(grain(s, t, 10.0)));
                let mut texel = overlay_2d_sample(c, v, overlay);
                texel = overlay_2d_sample(texel, smoke.rgb(s, t), soft_light);
                overlay_1d(texel, map)
            })
        }

        FilterId::Sutro => {
            let map = a.get("sutro/map.png")?;
            let metal = a.get("sutro/metal.png")?;
            let edge_burn = a.get("sutro/edge_burn.png")?;
            let black_overlay = a.get("shared/black_overlay_map.png")?;
            let soft_light = a.get("shared/soft_light_map.png")?;
            run!(move |s, t, c| {
                let mut texel = overlay_2d(c, radial_d(s, t), black_overlay);
                let rgb_prime = [0.1019, 0.0, 0.0];
                let m = dot([0.3, 0.59, 0.11], texel) - 0.03058;
                texel = mix3(texel, add(rgb_prime, splat(m)), 0.32);
                texel = overlay_2d_sample(texel, metal.rgb(s, t), soft_light);
                texel = mul(texel, edge_burn.rgb(s, t));
                overlay_rgb(texel, map)
            })
        }

        FilterId::Toaster => {
            let map = a.get("toaster/map.png")?;
            let metal = a.get("toaster/metal.png")?;
            let color_shift = a.get("toaster/color_shift_map.png")?;
            let overlay = a.get("toaster/overlay_map.png")?;
            let soft_light = a.get("toaster/soft_light_map.png")?;
            run!(move |s, t: f32, c| {
                // Flip the y-component of staticTexCoord to match iOS
                let metal_sample = metal.rgb(s, 1.0 - t);
                let mut texel = overlay_2d_sample(c, metal_sample, soft_light);
                texel = overlay_1d(texel, map);
                texel = overlay_2d(texel, radial_d(s, t), overlay);
                overlay_1d(texel, color_shift)
            })
        }

        FilterId::Valencia => {
            let map = a.get("valencia/map.png")?;
            let gradient = a.get("valencia/gradient_map.png")?;
            const SAT: [f32; 9] = [
                1.1402, -0.0598, -0.061, -0.1174, 1.0826, -0.1186, -0.0228, -0.0228, 1.1772,
            ];
            run!(move |_s, _t, c| {
                let mut texel = overlay_rgb(c, map);
                texel = mat3_mul(&SAT, texel);
                let luma = dot([0.3, 0.59, 0.11], texel);
                [
                    gradient.sample(luma, texel[0])[0],
                    gradient.sample(luma, texel[1])[1],
                    gradient.sample(luma, texel[2])[2],
                ]
            })
        }

        FilterId::Walden => {
            let map = a.get("walden/map.png")?;
            let vignette = a.get("shared/vignette_map.png")?;
            run!(move |s, t, c| overlay_2d(overlay_rgb(c, map), radial_d(s, t), vignette))
        }

        FilterId::Willow => {
            let glow = a.get("willow/glowField.png")?;
            let overlay = a.get("willow/overlayMap81.png")?;
            let vignette = a.get("willow/willowVignette.png")?;
            let soft_light = a.get("willow/willowSoftLight100.png")?;
            let border = a.get("willow/borderTexture.png")?;
            let map = a.get("willow/willowMap.png")?;
            run!(move |s, t, c| willow(s, t, c, glow, overlay, vignette, soft_light, border, map))
        }

        FilterId::XPro2 => {
            let map = a.get("x_pro2/map.png")?;
            let vignette = a.get("shared/vignette_map_plus_darker.png")?;
            run!(move |s, t, c| {
                let d = radial_d(s, t);
                let sampled = overlay_1d(c, vignette);
                let value = smoothstep(0.0, 1.25, d.powf(1.35) / 1.65);
                overlay_1d(mix3(c, sampled, value), map)
            })
        }
    }
}

/// Pins a closure to the `filter(s, t, color)` signature so its argument types are inferred.
#[inline]
fn shader<F: Fn(f32, f32, V3) -> V3 + Sync>(f: F) -> F {
    f
}

/// Ludwig / Slumber "bottom dark fill gradient" (overlay-blended, fading out toward the top).
#[inline]
fn bottom_fill(texel: V3, grad_coord: f32, opacity: f32) -> V3 {
    // vec4 gradStart = vec4(vec3(0.125), 1.0); vec4 gradEnd = vec4(vec3(0.258), 0.0);
    let grad_rgb = mix(0.125, 0.258, grad_coord);
    let grad_a = mix(1.0, 0.0, grad_coord);
    let grad_blend = blend_overlay(texel, splat(grad_rgb));
    let op = opacity * grad_a;
    add(mul(splat(op), grad_blend), mul(splat(1.0 - op), texel))
}

/// Amaro and Rise share one shader: noisy blackboard overlay, then RGB curves.
fn blackboard_filter(a: &Assets, src: &Frame, k: f32, map: &str, overlay: &str) -> Result<Frame> {
    let map = a.get(map)?;
    let overlay = a.get(overlay)?;
    let blackboard = a.get("shared/blackboard.png")?;
    Ok(src.map_pixels(|s, t, c| {
        let bb = add(blackboard.rgb(s, t), splat(grain(s, t, 10.0)));
        let texel = overlay_2d_sample(c, bb, overlay);
        mix3(c, overlay_rgb(texel, map), k)
    }))
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn willow(
    s: f32,
    t: f32,
    c: V3,
    glow: &Lut,
    overlay: &Lut,
    vignette: &Lut,
    soft_light: &Lut,
    border: &Lut,
    map: &Lut,
) -> V3 {
    // Desaturate
    let mut texel = splat(dot(c, [0.299, 0.587, 0.114]));
    // Overlay the glow map (note: glow is the *base*, the photo is the blend)
    let g = add(glow.rgb(s, t), splat(grain(s, t, 8.0)));
    texel = overlay_2d_sample(g, texel, overlay);
    // Soft light the vignette, with a 20/1024 px border shade on each edge
    const EDGE: f32 = 0.01953125;
    let mut shade = [0.0f32; 3];
    let mut edge = |n: f32| shade = add(shade, border.rgb(n, 0.5));
    if s <= EDGE {
        edge(s / EDGE);
    }
    if s >= 1.0 - EDGE {
        edge((1.0 - s) / EDGE);
    }
    if t <= EDGE {
        edge(t / EDGE);
    }
    if t >= 1.0 - EDGE {
        edge((1.0 - t) / EDGE);
    }
    let v = add(vignette.rgb(s, t), shade);
    texel = overlay_2d_sample(v, texel, soft_light);
    // Curves (monochrome at this point, so one lookup)
    map.rgb(texel[0], 0.5)
}

/// Composite the filter's frame (alpha-over, stretched to the image like the GL quad).
pub fn apply_border(id: FilterId, a: &Assets, src: &Frame) -> Result<Frame> {
    let Some(key) = id.border_texture() else {
        return Ok(src.clone());
    };
    let border = a.get(key)?;
    Ok(src.map_pixels(|s, t, c| {
        let b = border.sample(s, 1.0 - t); // PNG row 0 is the top edge of the photo
        mix3(c, [b[0], b[1], b[2]], b[3])
    }))
}

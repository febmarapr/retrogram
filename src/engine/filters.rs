//! The Instagram filters, ported from the decrypted GLSL in Instagram 7.1.0
//! (`libscrambler.so`). The shader for each filter is in `extracted/shaders/<Name>.glsl`
//! (photo filters) or `extracted/shaders/video/<Name>.glsl` (video filters) once the extractor has run.
//!
//! Every filter shader shares the same `main()`:
//! ```glsl
//! gl_FragColor = color * (1.0 - u_filterStrength) + filter(color) * u_filterStrength;
//! ```
//! `VIDEO_MODE` (filled in by `preProcessShaderSource()`) is true when filtering video: the photo
//! filters then skip their texture overlays (grain, metal, edge burn, glow) and some use a fixed
//! vignette distance. The `LOW_END` device fix is a no-op here.

use super::frame::Frame;
use super::glsl::*;
use super::lut::Lut;
use crate::assets::Assets;
use anyhow::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterId {
    Normal,
    // 2015 video filters that later became photo filters
    Clarendon,
    Gingham,
    Moon,
    // photo filters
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
    // remaining video filters
    Stinson,
    Vesper,
    Maven,
    Ginza,
    Skyline,
    Dogpatch,
    Brooklyn,
    Helena,
    Ashby,
    Charmes,
}

impl FilterId {
    /// Tray order: Normal, the three 2015 video filters that were promoted first, the photo
    /// filters in the 7.x app order, then the rest of the video filters.
    pub const ALL: [FilterId; 41] = [
        FilterId::Normal,
        FilterId::Clarendon,
        FilterId::Gingham,
        FilterId::Moon,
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
        FilterId::Stinson,
        FilterId::Vesper,
        FilterId::Maven,
        FilterId::Ginza,
        FilterId::Skyline,
        FilterId::Dogpatch,
        FilterId::Brooklyn,
        FilterId::Helena,
        FilterId::Ashby,
        FilterId::Charmes,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FilterId::Normal => "Normal",
            FilterId::Clarendon => "Clarendon",
            FilterId::Gingham => "Gingham",
            FilterId::Moon => "Moon",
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
            FilterId::Stinson => "Stinson",
            FilterId::Vesper => "Vesper",
            FilterId::Maven => "Maven",
            FilterId::Ginza => "Ginza",
            FilterId::Skyline => "Skyline",
            FilterId::Dogpatch => "Dogpatch",
            FilterId::Brooklyn => "Brooklyn",
            FilterId::Helena => "Helena",
            FilterId::Ashby => "Ashby",
            FilterId::Charmes => "Charmes",
        }
    }

    /// True for filters that shipped as video-only filters in the 7.1.0 app.
    pub fn is_video_filter(self) -> bool {
        matches!(
            self,
            FilterId::Clarendon
                | FilterId::Gingham
                | FilterId::Moon
                | FilterId::Stinson
                | FilterId::Vesper
                | FilterId::Maven
                | FilterId::Ginza
                | FilterId::Skyline
                | FilterId::Dogpatch
                | FilterId::Brooklyn
                | FilterId::Helena
                | FilterId::Ashby
                | FilterId::Charmes
        )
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

/// Apply a filter at `strength` (0..1) to the whole frame. `video` selects the shaders' `VIDEO_MODE` path.
pub fn apply(id: FilterId, a: &Assets, src: &Frame, strength: f32, video: bool) -> Result<Frame> {
    if id == FilterId::Normal || strength <= 0.0 {
        return Ok(src.clone());
    }
    let k = strength.min(1.0);
    let photo = !video;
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

        // --- Classic photo filters ---------------------------------------------------
        FilterId::Amaro | FilterId::Rise => {
            let (map, overlay) = if id == FilterId::Amaro {
                ("amaro/map.png", "amaro/overlay_map.png")
            } else {
                ("rise/map.png", "shared/overlay_map.png")
            };
            let map = a.get(map)?;
            let overlay = a.get(overlay)?;
            let blackboard = a.get("shared/blackboard.png")?;
            run!(move |s, t, c| {
                let mut texel = c;
                if photo {
                    let bb = add(blackboard.rgb(s, t), splat(grain(s, t, 10.0)));
                    texel = overlay_2d_sample(texel, bb, overlay);
                }
                overlay_rgb(texel, map)
            })
        }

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
                let d = if video { 0.3 } else { radial_d(s, t) };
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
                let d = if video { 0.4 } else { radial_d(s, t_inv) };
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
                let mut texel = c;
                if photo {
                    texel = mul(texel, edge_burn.rgb(s, t));
                }
                texel = overlay_rgb(texel, map);
                let grad = gradient.rgb(dot([0.30, 0.59, 0.11], texel), 0.5);
                let fin = overlay_2d_sample(texel, grad, soft_light);
                let metal_sample = if video { splat(0.5) } else { metal.rgb(s, t) };
                overlay_2d_sample(fin, metal_sample, soft_light)
            })
        }

        FilterId::Hudson => {
            let map = a.get("hudson/map.png")?;
            let blowout = a.get("hudson/blowout.png")?;
            let overlay = a.get("shared/overlay_map.png")?;
            run!(move |s, t, c| {
                let mut texel = c;
                if photo {
                    texel = overlay_2d_sample(texel, blowout.rgb(s, t), overlay);
                }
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
            run!(move |s, t, c| {
                let texel = overlay_rgb(c, map);
                if photo {
                    overlay_2d(texel, radial_d(s, t), vignette)
                } else {
                    texel
                }
            })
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
                if photo {
                    let g = add(glow.rgb(s, t), splat(grain(s, t, 10.0)));
                    texel = overlay_2d_sample(texel, g, overlay);
                }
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
                let mut texel = c;
                if photo {
                    let v = add(vignette.rgb(s, t), splat(grain(s, t, 10.0)));
                    texel = overlay_2d_sample(texel, v, overlay);
                    texel = overlay_2d_sample(texel, smoke.rgb(s, t), soft_light);
                }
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
                let mut texel = c;
                if photo {
                    texel = overlay_2d(texel, radial_d(s, t), black_overlay);
                }
                let rgb_prime = [0.1019, 0.0, 0.0];
                let m = dot([0.3, 0.59, 0.11], texel) - 0.03058;
                texel = mix3(texel, add(rgb_prime, splat(m)), 0.32);
                if photo {
                    texel = overlay_2d_sample(texel, metal.rgb(s, t), soft_light);
                    texel = mul(texel, edge_burn.rgb(s, t));
                }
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
                let mut texel = c;
                if photo {
                    // Flip the y-component of staticTexCoord to match iOS
                    let metal_sample = metal.rgb(s, 1.0 - t);
                    texel = overlay_2d_sample(texel, metal_sample, soft_light);
                }
                texel = overlay_1d(texel, map);
                if photo {
                    texel = overlay_2d(texel, radial_d(s, t), overlay);
                }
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
            run!(move |s, t, c| {
                let d = if video { 0.6 } else { radial_d(s, t) };
                overlay_2d(overlay_rgb(c, map), d, vignette)
            })
        }

        FilterId::Willow => {
            let glow = a.get("willow/glowField.png")?;
            let overlay = a.get("willow/overlayMap81.png")?;
            let vignette = a.get("willow/willowVignette.png")?;
            let soft_light = a.get("willow/willowSoftLight100.png")?;
            let border = a.get("willow/borderTexture.png")?;
            let map = a.get("willow/willowMap.png")?;
            let tex = WillowTextures {
                glow,
                overlay,
                vignette,
                soft_light,
                border,
                map,
            };
            run!(move |s, t, c| willow(s, t, c, &tex, video))
        }

        FilterId::XPro2 => {
            let map = a.get("x_pro2/map.png")?;
            let vignette = a.get("shared/vignette_map_plus_darker.png")?;
            run!(move |s, t, c| {
                let mut texel = c;
                if photo {
                    let d = radial_d(s, t);
                    let sampled = overlay_1d(texel, vignette);
                    let value = smoothstep(0.0, 1.25, d.powf(1.35) / 1.65);
                    texel = mix3(texel, sampled, value);
                }
                overlay_1d(texel, map)
            })
        }

        // --- Video filters (extracted/shaders/video/*.glsl) ----------------------------
        FilterId::Ashby => {
            let tonemap = a.get("video/ashby/tonemap.png")?;
            let levels = a.get("video/ashby/levels.png")?;
            run!(move |_s, _t, c| {
                // look up luma map and do slight luma adjust
                let luma = dot(REC709, c);
                let adjust = tonemap.sample(luma, 0.5)[0];
                let diff = 1.0 + adjust - luma;
                let mut texel = mix3(c, mul(c, splat(diff)), 0.5);
                // levels 2
                texel = overlay_1d(texel, levels);
                // slight saturation boost
                mix3(texel, splat(dot(REC709, texel)), -0.1)
            })
        }

        FilterId::Brooklyn | FilterId::Vesper => {
            let key = if id == FilterId::Brooklyn {
                "video/brooklyn/curves.png"
            } else {
                "video/vesper/map.png"
            };
            let map = a.get(key)?;
            run!(move |_s, _t, c| overlay_1d(c, map))
        }

        FilterId::Charmes => {
            let map = a.get("video/charmes/map.png")?;
            run!(move |_s, _t, c| overlay_1d(min3(mul(c, splat(1.14)), 1.0), map))
        }

        FilterId::Clarendon => {
            let map = a.get("video/clarendon/Glacial1.png")?;
            let map2 = a.get("video/clarendon/Glacial2.png")?;
            run!(move |_s, _t, c| {
                // apply lgg curves
                let mut texel = overlay_1d(c, map);
                // darken shadows + saturation
                let luma = dot(REC709, texel);
                let shadow_coeff = 0.35 * (1.0 - luma).max(0.0);
                let crushed = texel.map(|v| (2.0 * v - 1.0).max(0.0));
                texel = mix3(texel, crushed, shadow_coeff);
                texel = mix3(texel, splat(luma), -0.3);
                // apply color curves
                overlay_1d(texel, map2)
            })
        }

        FilterId::Dogpatch => {
            let map1 = a.get("video/dogpatch/curves1.png")?;
            let lgg = a.get("video/dogpatch/curves_lgg.png")?;
            run!(move |_s, _t, c| {
                // exposure adjust B'=B*2^(EV/2.2), EV = 0.4
                let mut texel = min3(mul(c, splat(1.1343)), 1.0);
                texel = overlay_1d(texel, map1);
                // desaturation
                let luma = splat(dot([0.309, 0.609, 0.082], texel));
                texel = mix3(texel, luma, 0.15);
                // lift-gamma-gain
                overlay_1d(texel, lgg)
            })
        }

        FilterId::Gingham => {
            let map = a.get("video/gingham/curves1.png")?;
            let lgg_map = a.get("video/gingham/curves_lgg.png")?;
            run!(move |_s, _t, c| {
                let mut texel = min3(mul(c, splat(1.1343)), 1.0);
                texel = overlay_1d(texel, map);
                // color effects on shadows
                let shadow_color = [0.956862, 0.0, 0.83529];
                let luma = dot([0.309, 0.609, 0.082], texel);
                let shadow_blend = mul(mul(splat(2.0), shadow_color), texel);
                let shadow_amount = 0.6 * (1.0 - 4.0 * luma).max(0.0);
                texel = mix3(texel, shadow_blend, shadow_amount);
                // lift-gamma-gain + ranged saturation (less lgg on shadows)
                let lgg = overlay_1d(texel, lgg_map);
                mix3(texel, lgg, (0.8 + luma).min(1.0))
            })
        }

        FilterId::Ginza => {
            let map1 = a.get("video/ginza/curves1.png")?;
            let map2 = a.get("video/ginza/curves2.png")?;
            run!(move |_s, _t, c| {
                let mut texel = overlay_1d(c, map1);
                let hsl = rgb_to_hsl(texel);
                let boosted =
                    hsl_to_rgb([hsl[0], (hsl[1] * 1.16).min(1.0), (hsl[2] * 1.06).min(1.0)]);
                texel = [
                    texel[0] * 0.309 + boosted[0] * (1.0 - 0.309),
                    texel[1] * 0.609 + boosted[1] * (1.0 - 0.609),
                    texel[2] * 0.082 + boosted[2] * (1.0 - 0.082),
                ];
                overlay_1d(texel, map2)
            })
        }

        FilterId::Helena => {
            let map1 = a.get("video/helena/epic_1.png")?;
            let map2 = a.get("video/helena/epic_2.png")?;
            run!(move |_s, _t, c| {
                // saturation boost
                let luma = dot(REC709, c);
                let mut texel = mix3(c, splat(luma), -0.17);
                texel = overlay_1d(texel, map1);
                // contrast boost - darken shadows with original luma
                texel = mix3(texel, mul(texel, texel), 0.8 * (1.0 - luma));
                // slight boost to highlights
                texel = mix3(texel, mul(texel, splat(1.1)), (luma - 0.5).max(0.0));
                overlay_1d(texel, map2)
            })
        }

        FilterId::Maven => {
            let map1 = a.get("video/maven/Lansdowne1.png")?;
            let map2 = a.get("video/maven/Lansdowne2.png")?;
            run!(move |_s, _t, c| {
                let original = c;
                let luma = dot(REC709, c);
                let mut texel = mix3(c, splat(luma), -0.17);
                // contrast boost - darken shadows
                texel = mix3(texel, mul(texel, [0.5, 0.3, 0.3]), 0.8 * (1.0 - luma));
                // slight boost to highlights
                texel = min3(
                    mix3(texel, mul(texel, [1.18, 1.15, 1.1]), (luma - 0.5).max(0.0)),
                    1.0,
                );
                texel = overlay_1d(texel, map1);
                texel = overlay_1d(texel, map2);
                // tone down
                mix3(texel, original, 0.1)
            })
        }

        FilterId::Moon => {
            let map1 = a.get("video/moon/curves1.png")?;
            let map2 = a.get("video/moon/curves2.png")?;
            run!(move |_s, _t, c| {
                let mut texel = overlay_1d(c, map1);
                let desat = splat(dot([0.7, 0.2, 0.1], texel));
                texel = mix3(texel, desat, 0.79);
                // channel-weighted bw conversion and exposure boost
                texel = splat((1.2 * dot([0.2, 0.7, 0.1], texel)).min(1.0));
                overlay_1d(texel, map2)
            })
        }

        FilterId::Skyline => {
            let map = a.get("video/skyline/curves.png")?;
            run!(move |_s, _t, c| {
                // Exposure adjust B'=B*2^(EV/2.2), EV = 0.5
                let mut texel = min3(mul(c, splat(1.1)), 1.0);
                texel = overlay_1d(texel, map);
                let highlight_color = [1.0, 1.0, 0.043137];
                let shadow_color = [0.97254, 0.486274, 0.0313725];
                let luma = dot([0.309, 0.609, 0.082], texel);
                // screen blend shadows, linear blend highlights
                let shadow_blend = [
                    1.0 - (1.0 - shadow_color[0]) * (1.0 - texel[0]),
                    1.0 - (1.0 - shadow_color[1]) * (1.0 - texel[1]),
                    1.0 - (1.0 - shadow_color[2]) * (1.0 - texel[2]),
                ];
                let highlight_blend = add(highlight_color, texel.map(|v| 2.0 * v - 1.0));
                let highlight_amount = 0.008 * (luma - 0.15);
                let shadow_amount = 0.07 * (1.0 - 3.0 * luma).max(0.0);
                texel = mix3(
                    mix3(texel, highlight_blend, highlight_amount),
                    shadow_blend,
                    shadow_amount,
                );
                // final saturation pass
                mix3(texel, splat(luma), -0.225)
            })
        }

        FilterId::Stinson => {
            let map = a.get("video/stinson/curves.png")?;
            run!(move |_s, _t, c| {
                // exposure adjust B'=B*2^(EV/2.2), EV = 0.3
                let mut texel = min3(mul(c, splat(1.099)), 1.0);
                texel = overlay_1d(texel, map);
                // ranged saturation: slight decrease in highlights/midtones, increase in shadows
                let luma = dot([0.309, 0.609, 0.082], texel);
                let mix_coeff = mix(0.1, -0.09, (1.0 - luma * 2.0).min(1.0));
                mix3(texel, splat(luma), mix_coeff)
            })
        }
    }
}

const REC709: V3 = [0.2126, 0.7152, 0.0722];

#[inline]
fn min3(v: V3, m: f32) -> V3 {
    v.map(|x| x.min(m))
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

struct WillowTextures<'a> {
    glow: &'a Lut,
    overlay: &'a Lut,
    vignette: &'a Lut,
    soft_light: &'a Lut,
    border: &'a Lut,
    map: &'a Lut,
}

#[inline]
fn willow(s: f32, t: f32, c: V3, tx: &WillowTextures, video: bool) -> V3 {
    // Desaturate
    let mut texel = splat(dot(c, [0.299, 0.587, 0.114]));
    if !video {
        // Overlay the glow map (note: glow is the *base*, the photo is the blend)
        let g = add(tx.glow.rgb(s, t), splat(grain(s, t, 8.0)));
        texel = overlay_2d_sample(g, texel, tx.overlay);
        // Soft light the vignette, with a 20/1024 px border shade on each edge
        const EDGE: f32 = 0.01953125;
        let mut shade = [0.0f32; 3];
        let mut edge = |n: f32| shade = add(shade, tx.border.rgb(n, 0.5));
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
        let v = add(tx.vignette.rgb(s, t), shade);
        texel = overlay_2d_sample(v, texel, tx.soft_light);
    }
    // Curves (monochrome at this point, so one lookup)
    tx.map.rgb(texel[0], 0.5)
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

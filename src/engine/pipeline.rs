//! Render order. The filter pass is the one that reads the photo through `transformedTexCoord`
//! (crop/rotate), so in the app it runs first. The tool passes then work on its output in
//! `staticTexCoord`, and the tilt-shift blur is applied to the "filtered master texture".
//!
//! [Camera: capture resolution + sensor noise] → Lux → Filter (strength) → Sharpen/Highlights/Shadows
//! → Structure → Basic adjust → Tilt shift → Border
//!
//! Camera stabilization is stateful across video frames, so it runs before `render`
//! (see [`super::camera::Stabilizer`]).

use super::blur::{TiltShape, tilt_shift_pass};
use super::camera::{self, CameraSettings};
use super::filters::{self, FilterId};
use super::frame::Frame;
use super::lut::Lut;
use super::tools::{self, BasicParams, LumParams};
use crate::assets::Assets;
use anyhow::Result;
use std::borrow::Cow;

/// The "Color" tool swatches.
/// APPROX: the exact RGB vectors come from Java; these are the obvious channel masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TintColor {
    Yellow,
    Orange,
    Red,
    Pink,
    Purple,
    Blue,
    Cyan,
    Green,
}

impl TintColor {
    pub const ALL: [TintColor; 8] = [
        TintColor::Yellow,
        TintColor::Orange,
        TintColor::Red,
        TintColor::Pink,
        TintColor::Purple,
        TintColor::Blue,
        TintColor::Cyan,
        TintColor::Green,
    ];

    pub fn rgb(self) -> [f32; 3] {
        match self {
            TintColor::Yellow => [1.0, 1.0, 0.0],
            TintColor::Orange => [1.0, 0.5, 0.0],
            TintColor::Red => [1.0, 0.0, 0.0],
            TintColor::Pink => [1.0, 0.0, 0.5],
            TintColor::Purple => [0.5, 0.0, 1.0],
            TintColor::Blue => [0.0, 0.0, 1.0],
            TintColor::Cyan => [0.0, 1.0, 1.0],
            TintColor::Green => [0.0, 1.0, 0.0],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TintColor::Yellow => "Yellow",
            TintColor::Orange => "Orange",
            TintColor::Red => "Red",
            TintColor::Pink => "Pink",
            TintColor::Purple => "Purple",
            TintColor::Blue => "Blue",
            TintColor::Cyan => "Cyan",
            TintColor::Green => "Green",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TiltMode {
    Off,
    Radial,
    Linear,
}

/// Editor state in Instagram's slider units (−100..100 or 0..100).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub filter: FilterId,
    pub strength: f32, // 0..100
    pub border: bool,

    pub lux: f32,        // 0..100
    pub brightness: f32, // -100..100
    pub contrast: f32,   // -100..100
    pub structure: f32,  // 0..100
    pub warmth: f32,     // -100..100
    pub saturation: f32, // -100..100
    pub fade: f32,       // 0..100
    pub highlights: f32, // -100..100
    pub shadows: f32,    // -100..100
    pub vignette: f32,   // 0..100
    pub sharpen: f32,    // 0..100

    pub tint_shadows: Option<TintColor>,
    pub tint_shadows_amount: f32, // 0..100
    pub tint_highlights: Option<TintColor>,
    pub tint_highlights_amount: f32, // 0..100

    pub tilt: TiltMode,
    /// Focus point in image space (0..1, y down from the top).
    pub tilt_origin: (f32, f32),
    /// Size of the sharp area, 0..100 (maps to the shader's `outerRadius`).
    pub tilt_size: f32,
    /// Linear tilt-shift band angle in degrees.
    pub tilt_angle: f32,

    /// Misc: old-iPhone camera emulation, applied before everything else.
    pub camera: CameraSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            filter: FilterId::Normal,
            strength: 100.0,
            border: false,
            lux: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            structure: 0.0,
            warmth: 0.0,
            saturation: 0.0,
            fade: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            vignette: 0.0,
            sharpen: 0.0,
            tint_shadows: None,
            tint_shadows_amount: 50.0,
            tint_highlights: None,
            tint_highlights_amount: 50.0,
            tilt: TiltMode::Off,
            tilt_origin: (0.5, 0.5),
            tilt_size: 30.0,
            tilt_angle: 0.0,
            camera: CameraSettings::default(),
        }
    }
}

impl Settings {
    /// Settings with the adjustments reset but the filter kept.
    pub fn reset_adjustments(&self) -> Settings {
        Settings {
            filter: self.filter,
            strength: self.strength,
            border: self.border,
            camera: self.camera.clone(),
            ..Settings::default()
        }
    }

    fn basic_params(&self) -> BasicParams {
        // APPROX: tint intensity 0..100 maps to 0..0.5 so the shader's `* 2.0` tops out at a full mix.
        let tint = |c: Option<TintColor>, amt: f32| match c {
            Some(c) => (amt / 200.0, c.rgb()),
            None => (0.0, [0.0; 3]),
        };
        let (tsi, tsc) = tint(self.tint_shadows, self.tint_shadows_amount);
        let (thi, thc) = tint(self.tint_highlights, self.tint_highlights_amount);
        BasicParams {
            brightness: self.brightness / 100.0,
            contrast: self.contrast / 100.0,
            saturation: self.saturation / 100.0,
            temperature: self.warmth / 100.0,
            vignette: self.vignette / 100.0,
            fade: self.fade / 100.0,
            tint_shadows_intensity: tsi,
            tint_highlights_intensity: thi,
            tint_shadows_color: tsc,
            tint_highlights_color: thc,
        }
    }

    fn lum_params(&self) -> LumParams {
        LumParams {
            sharpen: self.sharpen / 100.0,
            highlights: self.highlights / 100.0,
            shadows: self.shadows / 100.0,
        }
    }
}

/// Generated textures shared across renders.
pub struct Generated {
    pub splines: Lut,
}

impl Generated {
    pub fn new() -> Self {
        Generated {
            splines: tools::shadow_splines(),
        }
    }
}

impl Default for Generated {
    fn default() -> Self {
        Self::new()
    }
}

/// What is being rendered. Video frames use the shaders' `VIDEO_MODE` path, and the frame
/// index re-seeds the camera grain so it moves like real sensor noise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Photo,
    Video { frame: u64 },
}

impl Media {
    pub fn is_video(self) -> bool {
        matches!(self, Media::Video { .. })
    }
}

/// Render a photo or one video frame.
pub fn render(
    src: &Frame,
    st: &Settings,
    assets: &Assets,
    generated: &Generated,
    media: Media,
) -> Result<Frame> {
    let eps = tools::TOOL_ON_EPSILON * 100.0;
    let video = media.is_video();
    let mut f = Cow::Borrowed(src);

    if st.camera.device.is_some() {
        let seed = match media {
            Media::Photo => 0x5EED,
            Media::Video { frame } => frame.wrapping_mul(0x9E37_79B9) ^ 0xF00D,
        };
        f = Cow::Owned(camera::sensor(&f, &st.camera, video, seed));
    }

    if st.lux > eps {
        f = Cow::Owned(tools::lux(&f, st.lux / 100.0));
    }

    f = Cow::Owned(filters::apply(
        st.filter,
        assets,
        &f,
        st.strength / 100.0,
        video,
    )?);

    let lum = st.lum_params();
    if !lum.is_identity() {
        f = Cow::Owned(tools::blurred_lum_adjust(&f, &lum, &generated.splines));
    }

    if st.structure.abs() > eps {
        f = Cow::Owned(tools::structure(&f, st.structure / 100.0));
    }

    let basic = st.basic_params();
    if !basic.is_identity() {
        f = Cow::Owned(tools::basic_adjust(&f, &basic));
    }

    if st.tilt != TiltMode::Off {
        let shape = match st.tilt {
            TiltMode::Linear => TiltShape::Linear {
                theta: st.tilt_angle.to_radians(),
            },
            _ => TiltShape::Radial,
        };
        // staticTexCoord has t pointing up.
        let origin = (st.tilt_origin.0, 1.0 - st.tilt_origin.1);
        let radius = (st.tilt_size / 100.0).max(0.02);
        let h = tilt_shift_pass(&f, shape, origin, radius, true);
        f = Cow::Owned(tilt_shift_pass(&h, shape, origin, radius, false));
    }

    if st.border {
        f = Cow::Owned(filters::apply_border(st.filter, assets, &f)?);
    }

    Ok(f.into_owned())
}

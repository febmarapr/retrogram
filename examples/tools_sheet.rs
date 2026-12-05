//! Renders each editing tool at an extreme setting on one photo, for checking the tools by eye
//! and timing them at Instagram's 1080 px preview size.
//!
//! `cargo run --release --example tools_sheet -- <photo> [out.png]`

use anyhow::Result;
use image::{GenericImage, RgbImage};
use retrogram::assets::Assets;
use retrogram::engine::pipeline::Generated;
use retrogram::engine::{Frame, Media, Settings, TiltMode, TintColor, render};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let input = args.next().expect("usage: tools_sheet <photo> [out.png]");
    let out = args.next().unwrap_or_else(|| "tools_sheet.png".into());

    let assets = Assets::load_default()?;
    let generated = Generated::new();
    let full = Frame::from_image(&image::open(&input)?).fit_within(1080);
    let d = Settings::default;
    let cases: Vec<(&str, Settings)> = vec![
        ("original", d()),
        ("lux 100", Settings { lux: 100.0, ..d() }),
        (
            "brightness +60",
            Settings {
                brightness: 60.0,
                ..d()
            },
        ),
        (
            "brightness -60",
            Settings {
                brightness: -60.0,
                ..d()
            },
        ),
        (
            "contrast +80",
            Settings {
                contrast: 80.0,
                ..d()
            },
        ),
        (
            "structure 100",
            Settings {
                structure: 100.0,
                ..d()
            },
        ),
        (
            "warmth +100",
            Settings {
                warmth: 100.0,
                ..d()
            },
        ),
        (
            "warmth -100",
            Settings {
                warmth: -100.0,
                ..d()
            },
        ),
        (
            "saturation -100",
            Settings {
                saturation: -100.0,
                ..d()
            },
        ),
        ("fade 100", Settings { fade: 100.0, ..d() }),
        (
            "highlights -100",
            Settings {
                highlights: -100.0,
                ..d()
            },
        ),
        (
            "shadows +100",
            Settings {
                shadows: 100.0,
                ..d()
            },
        ),
        (
            "vignette 100",
            Settings {
                vignette: 100.0,
                ..d()
            },
        ),
        (
            "sharpen 100",
            Settings {
                sharpen: 100.0,
                ..d()
            },
        ),
        (
            "tint sh blue / hi yellow",
            Settings {
                tint_shadows: Some(TintColor::Blue),
                tint_highlights: Some(TintColor::Yellow),
                tint_shadows_amount: 100.0,
                tint_highlights_amount: 100.0,
                ..d()
            },
        ),
        (
            "tilt radial",
            Settings {
                tilt: TiltMode::Radial,
                tilt_origin: (0.5, 0.45),
                ..d()
            },
        ),
        (
            "tilt linear",
            Settings {
                tilt: TiltMode::Linear,
                tilt_origin: (0.5, 0.45),
                tilt_size: 15.0,
                ..d()
            },
        ),
        (
            "everything + border",
            Settings {
                filter: retrogram::engine::FilterId::XPro2,
                border: true,
                lux: 40.0,
                structure: 40.0,
                fade: 30.0,
                vignette: 40.0,
                sharpen: 30.0,
                tilt: TiltMode::Radial,
                ..d()
            },
        ),
    ];

    let tile = 300u32;
    let cols = 6u32;
    let rows = (cases.len() as u32).div_ceil(cols);
    let mut sheet = RgbImage::new(cols * tile, rows * tile);
    for (i, (name, st)) in cases.iter().enumerate() {
        let start = std::time::Instant::now();
        let img = render(&full, st, &assets, &generated, Media::Photo)?;
        println!(
            "{name:<26} {:>7.1} ms  ({}x{})",
            start.elapsed().as_secs_f32() * 1000.0,
            img.w,
            img.h
        );
        let thumb = img.square_thumbnail(tile).to_rgb_image();
        sheet.copy_from(&thumb, (i as u32 % cols) * tile, (i as u32 / cols) * tile)?;
    }
    sheet.save(&out)?;
    println!("wrote {out}");
    Ok(())
}

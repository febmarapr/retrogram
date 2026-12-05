//! Renders every filter on one photo into a grid, for checking the filters by eye.
//!
//! `cargo run --release --example contact_sheet -- <photo> [out.png] [tile px]`

use anyhow::Result;
use image::{GenericImage, RgbImage};
use retrogram::assets::Assets;
use retrogram::engine::pipeline::Generated;
use retrogram::engine::{FilterId, Frame, Media, Settings, render};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let input = args
        .next()
        .expect("usage: contact_sheet <photo> [out.png] [tile px]");
    let out = args.next().unwrap_or_else(|| "contact_sheet.png".into());
    let tile: u32 = args.next().map(|s| s.parse().unwrap()).unwrap_or(320);

    let assets = Assets::load_default()?;
    let generated = Generated::new();
    let src = Frame::from_image(&image::open(&input)?).square_thumbnail(tile);

    let cols = 7u32;
    let rows = (FilterId::ALL.len() as u32).div_ceil(cols);
    let mut sheet = RgbImage::new(cols * tile, rows * tile);
    let start = std::time::Instant::now();
    for (i, id) in FilterId::ALL.iter().enumerate() {
        let st = Settings {
            filter: *id,
            ..Settings::default()
        };
        let img = render(&src, &st, &assets, &generated, Media::Photo)?.to_rgb_image();
        sheet.copy_from(&img, (i as u32 % cols) * tile, (i as u32 / cols) * tile)?;
        println!("{:>2} {}", i, id.name());
    }
    println!(
        "rendered {} filters in {:?}",
        FilterId::ALL.len(),
        start.elapsed()
    );
    sheet.save(&out)?;
    println!("wrote {out}");
    Ok(())
}

//! Apply a filter (and optionally old-iPhone camera emulation) to a video from the command line.
//! Needs FFmpeg and assets/.
//!
//! cargo run --release --example filter_video -- <in.mp4> <out.mp4> <Filter> [preset] [camera flags]
//!   preset: original | high | normal | low | verylow, or a bitrate like 2500k
//!   camera flags: --camera "iPhone 6"  --iso 800  --stab off|standard|cinematic  --no-noise

use anyhow::{Context, Result, bail};
use retrogram::assets::Assets;
use retrogram::engine::camera::{Device, Stabilizer, VideoStabilization};
use retrogram::engine::pipeline::Generated;
use retrogram::engine::{FilterId, Media, Settings, render};
use retrogram::export::{ExportOptions, Preset};
use retrogram::video::{self, Decoder, EncodeSettings, Encoder, Ffmpeg, VideoQuality};
use std::path::PathBuf;
use std::time::Instant;

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut st = Settings::default();
    // Pull out the --flags first; what remains is positional.
    let mut i = 0;
    while i < args.len() {
        if !args[i].starts_with("--") {
            i += 1;
            continue;
        }
        let flag = args.remove(i);
        let mut value = || {
            (i < args.len())
                .then(|| args.remove(i))
                .with_context(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--camera" => {
                let v = value()?;
                st.camera.device = Some(
                    Device::ALL
                        .into_iter()
                        .find(|d| d.name().eq_ignore_ascii_case(&v))
                        .with_context(|| format!("unknown device {v}"))?,
                );
            }
            "--iso" => st.camera.iso = value()?.parse().context("bad ISO")?,
            "--stab" => {
                st.camera.stabilization = match value()?.to_ascii_lowercase().as_str() {
                    "off" => VideoStabilization::Off,
                    "standard" => VideoStabilization::Standard,
                    "cinematic" => VideoStabilization::Cinematic,
                    v => bail!("unknown stabilization {v}"),
                }
            }
            "--no-noise" => st.camera.noise = false,
            f => bail!("unknown flag {f}"),
        }
    }
    if args.len() < 3 {
        bail!(
            "usage: filter_video <in> <out.mp4> <Filter> [original|high|normal|low|verylow|<kbps>k] \
             [--camera \"iPhone 6\"] [--iso 800] [--stab off|standard|cinematic] [--no-noise]"
        );
    }
    let (input, output) = (PathBuf::from(&args[0]), PathBuf::from(&args[1]));
    st.filter = FilterId::ALL
        .into_iter()
        .find(|f| f.name().eq_ignore_ascii_case(&args[2]))
        .with_context(|| format!("unknown filter {}", args[2]))?;
    let mut opts = ExportOptions::default();
    match args.get(3).map(|s| s.to_ascii_lowercase()).as_deref() {
        None | Some("original") => opts.apply_preset(Preset::Original),
        Some("high") => opts.apply_preset(Preset::High),
        Some("normal") => opts.apply_preset(Preset::Normal),
        Some("low") => opts.apply_preset(Preset::Low),
        Some("verylow") => opts.apply_preset(Preset::VeryLow),
        Some(k) => {
            let kbps = k.trim_end_matches('k').parse().context("bad bitrate")?;
            opts.video_quality = VideoQuality::Bitrate(kbps);
        }
    }

    let ff = Ffmpeg::locate().context("FFmpeg not found")?;
    let info = video::probe(&ff, &input)?;
    let (w, h) = opts.video_dims(info.width, info.height);
    let mode = st.camera.active_stabilization();
    println!(
        "{info:?} -> {w}x{h} {:?}, camera {:?}, stabilization {mode:?}",
        opts.video_quality, st.camera.device
    );
    let assets = Assets::load_default()?;
    let generated = Generated::new();

    let mut dec = Decoder::open(&ff, &input, 0.0, w, h)?;
    let mut enc = Encoder::create(
        &ff,
        &output,
        &input,
        &EncodeSettings {
            width: w,
            height: h,
            fps: info.fps,
            quality: opts.video_quality.clone(),
            audio_kbps: opts.audio_kbps,
        },
    )?;
    let mut stab = Stabilizer::new(mode, info.fps);
    let start = Instant::now();
    let mut n = 0;
    let mut ended = false;
    while !ended {
        let ready = match dec.next_frame()? {
            Some(f) => stab.push(f),
            None => {
                ended = true;
                stab.finish()
            }
        };
        for frame in ready {
            enc.write(&render(
                &frame,
                &st,
                &assets,
                &generated,
                Media::Video { frame: n },
            )?)?;
            n += 1;
        }
    }
    enc.finish()?;
    let secs = start.elapsed().as_secs_f64();
    let bytes = std::fs::metadata(&output)?.len();
    println!(
        "{n} frames in {secs:.1}s ({:.1} fps), {:.2} MB",
        n as f64 / secs,
        bytes as f64 / 1e6
    );
    Ok(())
}

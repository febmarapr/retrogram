# Retrogram

A desktop photo and video editor, written in Rust, that recreates how classic Instagram (Android 7.1.0, 2015) filtered and edited pictures.

The filters aren't look-alikes. Instagram's original GLSL shaders and lookup textures were recovered from the app's own APK, and each filter is a line-by-line port of that shader to a CPU renderer that emulates the GPU pipeline, 8-bit quantization included.

## Features

- **41 filters**: Normal, the 27 classic photo filters (Amaro, Valencia, X-Pro II, Lo-Fi, Earlybird, Nashville, 1977, Kelvin, Willow, …), and the 13 video filters (Clarendon, Gingham, Moon, Ashby, Brooklyn, Charmes, Dogpatch, Ginza, Helena, Maven, Skyline, Stinson, Vesper). Each has a strength slider, and the filters that had one have their frame border.
- **Edit tools**, ported from Instagram's tool shaders:
  - Lux
  - Brightness, Contrast, Structure, Warmth, Saturation, Fade
  - Color (shadow and highlight tints)
  - Highlights, Shadows
  - Vignette, Sharpen
  - Tilt Shift (radial or linear)
- **Video**:
  - Opens mp4, mov, m4v, webm, mkv, avi and more.
  - Plays back with live filtering and has a scrubbable timeline.
  - Exports to H.264/AAC MP4 and keeps the original audio.
  - On video, the photo filters run in the shaders' own `VIDEO_MODE`, as Instagram did: no grain, vignettes or light leaks.
- **Old-iPhone camera emulation (MISC tab)**, applied before the filter:
  - Emulates an iPhone 3GS through 6s Plus: capture resolution and sensor grain, with an ISO slider limited to the device's range.
  - Video stabilization, Standard or Cinematic, on the iPhones that had it.
  - Still image stabilization (digital or optical) on photos.
- **Export presets**:

  | Preset | Photo | Video |
  |---|---|---|
  | Original | full size, JPEG quality 95 | full size, x264 CRF 18 |
  | High | 2048 px, quality 92 | 1080p, 8 Mbps |
  | Normal | 1080 px, quality 85 | 720p, 3.5 Mbps |
  | Low | 640 px, quality 70 | 480p, 1 Mbps |
  | Very low | 320 px, quality 40 | 240p, 250 kbps |

  Custom lets you pick any resolution, JPEG or PNG output, any video bitrate (e.g. 2.5 Mbps) or constant quality, and an audio bitrate. The dialog shows the output size and an estimated file size.
- **Comparing**: press and hold on the image to see the original. For photos, holding Space works too.

## Getting started

You need a recent stable Rust toolchain (edition 2024). Video also needs [FFmpeg](https://ffmpeg.org/) (`ffmpeg` and `ffprobe`); photos work without it.

```sh
# Windows: winget install Gyan.FFmpeg   macOS: brew install ffmpeg   Debian/Ubuntu: apt install ffmpeg

# 1. Pull the filter textures and shaders out of the APKs in ref/ (first run only)
cargo run --release --bin extract

# 2. Run the app, optionally with a photo or video to open
cargo run --release
cargo run --release -- path/to/photo.jpg
```

The app looks for textures in `assets/filters`. It also checks `$RETROGRAM_ASSETS`, the folder next to the executable, and the crate root. It finds FFmpeg on `PATH`, in the winget install folders, next to the executable, or via `$RETROGRAM_FFMPEG`.

### Using it

1. Drag a photo or video onto the window, or press **Ctrl+O**.
2. **FILTER**: pick a filter in the strip at the bottom and set its strength. **←** / **→** cycle through the filters.
3. **EDIT**: use the adjustment tools. For Tilt Shift, click or drag on the image to move the focus point.
4. **MISC**: pick an old iPhone to shoot it on.
5. **Export…** (**Ctrl+S**): choose a quality preset or Custom settings, then save. A progress bar with a Cancel button shows while a video exports.

For videos, **Space** plays and pauses, and the timeline under the image scrubs.

### Command-line tools

```sh
# Filter a video without the GUI, optionally through an emulated iPhone camera
cargo run --release --example filter_video -- in.mp4 out.mp4 Clarendon normal \
    --camera "iPhone 6" --stab cinematic --iso 800

# Contact sheet of every filter / every tool on a photo
cargo run --release --example contact_sheet -- photo.jpg filters.png
cargo run --release --example tools_sheet   -- photo.jpg tools.png
```

## Old-iPhone camera emulation

This feature reproduces what the phone's camera did to a shot before Instagram's filters ran. It follows Apple's [TN2409: Video Stabilization](https://developer.apple.com/library/archive/technotes/tn2409/_index.html) and the [iOS Device Compatibility: Cameras](https://developer.apple.com/library/archive/documentation/DeviceInformation/Reference/iOSDeviceCompatibility/Cameras/Cameras.html) reference.

| Device | Stills | Video | ISO | Video stabilization | Still stabilization |
|---|---|---|---|---|---|
| iPhone 3GS | 3 MP | 480p30 | 70–1000* | none | none |
| iPhone 4 | 5 MP | 720p30 | 80–1000* | none | none |
| iPhone 4S | 8 MP | 1080p30 | 64–800* | standard | none |
| iPhone 5 | 8 MP | 1080p30 | 50–3200* | standard | none |
| iPhone 5s | 8 MP | 1080p30 | 32–2000* | standard | digital |
| iPhone 6 | 8 MP | 1080p60 | 29–1856 | standard + cinematic | digital |
| iPhone 6 Plus | 8 MP | 1080p60 | 29–1856 | standard + cinematic | optical + digital |
| iPhone 6s | 12 MP | 4K30 | 23–1472 | standard + cinematic | digital |
| iPhone 6s Plus | 12 MP | 4K30 | 23–1472 | standard + cinematic | optical + digital |

\* Typical values from photo metadata. Apple's reference only lists ISO ranges from the iPhone 6 on.

- **Capture resolution**: the image is downsampled to the camera's still or video size, then scaled back up.
- **Sensor noise**: luminance grain plus blotchy chroma noise. It grows with ISO, is strongest in the shadows and fades where the sensor clips. On video it changes every frame.
- **Video stabilization**: the camera's motion is estimated between frames with coarse-to-fine Lucas–Kanade. The frame is then cropped and shifted to follow a smoothed path.
  - *Standard* is causal and low-latency.
  - *Cinematic* looks about 0.5 s ahead and crops more. Apple describes it as reducing the field of view more and adding latency.
  - On a jittery test clip, frame-to-frame PSNR went from 25 dB (raw) to 33 dB (Standard) and 46 dB (Cinematic).
- **Still image stabilization**: in low light, multi-frame fusion (5s and later) or OIS (Plus models) gives less noise for the same exposure. Here it lowers the grain.

Apple doesn't publish crop amounts or noise levels, so those are tuned approximations and are marked `APPROX:` in [`src/engine/camera.rs`](src/engine/camera.rs).

## How it works

```
decode ─► [stabilize] ─► camera sensor ─► Lux ─► Filter (strength) ─► Sharpen/Highlights/Shadows
       ─► Structure ─► Basic adjust ─► Tilt shift ─► Border ─► encode / save
```

- **`src/extract/`**: the extractor.
  - Instagram stored each shader in its native library as an encrypted string. The cipher is a monoalphabetic substitution whose 128-entry key table sits in the same library. The extractor decrypts the shaders and keeps only GLSL.
  - It also decodes the ETC1 `.pkm` textures to PNG.
- **`src/engine/`**: a CPU emulation of the GL pipeline.
  - `Frame` is an 8-bit framebuffer, and `Lut` samples like `texture2D` with `GL_LINEAR`.
  - `glsl.rs` has the GLSL built-ins and Instagram's blend macros.
  - `filters.rs` has one ported shader per filter, and `tools.rs` has the edit tools.
  - `camera.rs` is the iPhone emulation.
- **`src/video.rs`**: FFmpeg over pipes (raw RGB in and out), rotation-aware probing, and H.264/AAC encoding.
- **`src/export.rs`**: the export presets and size estimates.
- **`src/app.rs`, `src/worker.rs`**: the egui UI and its render, playback and export threads.

A few inputs came from Java code rather than shaders, so they are approximated and marked `APPROX:`: the shadow/highlight spline texture, some blur radii, the Lux clip limit, Structure's detail map, and the Color tool's swatch vectors. See [AGENTS.md](AGENTS.md) for details.

## Development

```sh
cargo test                                # unit tests (no assets needed)
cargo clippy --all-targets -- -D warnings
cargo fmt
```

## Legal

Retrogram is an independent research and educational project. It is not affiliated with or endorsed by Instagram, Meta or Apple. Instagram's shaders, textures and APKs belong to their owners.

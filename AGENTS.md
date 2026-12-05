# AGENTS.md

Guidance for AI coding agents (Claude Code, Codex, etc.) working in this repository.

## Project goal

`retrogram` is a Rust desktop app (egui/eframe) that replicates, 1:1, how classic Instagram (Android 7.1.0, 2015) applied filters and edits to photos and videos. You drag and drop a photo or video, pick one of the 27 photo filters, 13 video filters (Clarendon, Gingham, Moon, Ashby, Brooklyn, Charmes, Dogpatch, Ginza, Helena, Maven, Skyline, Stinson, Vesper) or Normal, set the filter strength, use the Edit tools (Lux, Brightness, Contrast, Structure, Warmth, Saturation, Color, Fade, Highlights, Shadows, Vignette, Tilt Shift, Sharpen), optionally emulate an old iPhone camera (MISC tab: capture resolution, sensor grain, video/still stabilization), and export at a chosen quality preset (Original / High / Normal / Low / Very low / Custom resolution + bitrate).

"1:1" means the filter math is a port of Instagram's **actual GLSL**, which was decrypted from the APK. Don't hand-tune a filter. If output looks wrong, diff the Rust against `extracted/shaders/<Name>.glsl`.

## Commands

```sh
cargo run --release --bin extract        # FIRST RUN: ref/ -> assets/filters (textures) + extracted/shaders (GLSL)
cargo run --release                      # the app (optionally: -- <photo or video>)
cargo test                               # unit tests (no assets needed)
cargo test <name_substring>              # single test, e.g. `cargo test identity_cube`
cargo clippy --all-targets -- -D warnings
cargo fmt
# visual checks (need assets/): write a grid PNG of every filter / every tool
cargo run --release --example contact_sheet -- <photo> out.png [tile px]
cargo run --release --example tools_sheet   -- <photo> out.png
cargo run --release --example filter_video  -- <in.mp4> <out.mp4> <Filter> [normal|low|2500k…]   # needs FFmpeg
```

Dev builds use `opt-level = 1` (deps at 3), so `cargo run` is usable. Use `--release` for timing.

## Architecture

- `src/lib.rs`: the library (engine, extraction, `video`, `export`). `src/main.rs`, `src/app.rs`, `src/worker.rs`: the GUI binary. `src/bin/extract.rs`: the extractor.
- **Engine (`src/engine/`)**: a CPU emulation of the GL pipeline.
  - `Frame` is an 8-bit RGB image, the equivalent of an RGBA8 framebuffer. Each pass maps one `Frame` to a new one and quantizes in between, as the GPU did.
  - `Frame::map_pixels` gives each pixel GL `staticTexCoord` `(s, t)` with **t pointing up** (t = 0 is the bottom row). The shaders depend on this: Ludwig/Slumber's "bottom" gradient, and the "flip y to match iOS" lines in Earlybird, Toaster and Perpetua.
  - `Lut` emulates `texture2D` with `GL_LINEAR` + `CLAMP_TO_EDGE`. Texture row 0 (the top of the PNG) is at v = 0.
  - `glsl.rs` holds the GLSL built-ins plus Instagram's preprocessor macros (`OVERLAY_1D/RGB/2D/2D_SAMPLE`, quoted at the top of the file), `ig_texture3D` (33³ cube) and the grain `rand`.
  - `filters.rs` has one `match` arm per filter, ported line by line. The texture bindings (uniform → PNG) come from texture paths in `classes.dex`. The video filters come from `extracted/shaders/video/*` and use the textures under `assets/filters/video/`.
  - `apply(..., video: bool)` emulates the shaders' `#ifdef VIDEO_MODE`: video drops the overlays (grain, metal, edge burn, glow, vignette maps) and changes a few constants (e.g. Brannan `d = 0.3`, Earlybird `0.4`, Walden `0.6`, Hefe metal `0.5`). `render()` passes `video = true` for every video frame, as Instagram did.
  - `tools.rs` ports `BasicAdjust`, `BlurredLumAdjust`, `StarLight` (Lux = CLAHE) and `Laplacian` (Structure). `blur.rs` has the Gaussian and the exact tilt-shift shader (`BlurDynamicFixedLoop`).
  - `camera.rs` is the MISC tab's old-iPhone emulation.
    - `Device::spec()` holds the per-device capture data.
    - `sensor()` does the capture resolution and the noise. It is stateless and is the first step of `render()`, seeded per video frame through `Media::Video { frame }`.
    - `Stabilizer` is stateful across frames: Lucas–Kanade translation, then EMA smoothing (Standard) or a centered window with about 0.5 s of lookahead (Cinematic), then a crop and shift. It runs *before* `render()` in playback, export and `examples/filter_video.rs`. Because Cinematic holds frames back, always drain it with `finish()`.
  - `pipeline.rs` defines `Settings`, stored in Instagram's slider units (−100..100 / 0..100), and `render()`. Pass order: Camera sensor (MISC) → Lux → Filter (strength) → Sharpen/Highlights/Shadows → Structure → Basic adjust → Tilt shift → Border.
- **Video (`src/video.rs`)**: shells out to the FFmpeg CLI. Frames go through pipes as raw `rgb24`. `probe` uses ffprobe and swaps w/h for rotation metadata. `Decoder` scales in ffmpeg and yields `Frame`s. `Encoder` writes H.264 (yuv420p, CRF or average bitrate) and maps in the source's audio as AAC. Child processes use `CREATE_NO_WINDOW`, because the release binary is a GUI-subsystem app. `Ffmpeg::locate` checks `$RETROGRAM_FFMPEG`, `PATH`, then the winget `Links`/`Packages/Gyan.FFmpeg*` folders, then the exe dir. Install FFmpeg with `winget install Gyan.FFmpeg`. Photos never need it.
- **Export options (`src/export.rs`)**: `ExportOptions` + `Preset`. A photo resolution is a long-edge limit; a video resolution is a short-edge limit (720p…) with dims rounded to even. Touching any control switches the preset to Custom. The size estimate is (video + audio bitrate) × duration, and there is none for CRF.
- **GUI**: `worker.rs` runs on a render thread and coalesces preview and seek requests to the latest one.
  - Photo previews render at 1080 px, Instagram's upload size. Video previews render at a 720 px long edge.
  - Playback runs on its own thread. It reads the latest `Settings` from a shared `Mutex`, paces by fps, drops frames when behind, and loops. On pause the UI sends `Seek` so the paused frame becomes the base for edits.
  - Export runs on its own thread. A video export is decode → `render(video=true)` → encode, with progress and a cancel `AtomicBool`. A cancelled or failed export deletes the partial file.
  - `app.rs` is the immediate-mode UI:
    - FILTER/EDIT tabs and a thumbnail strip; video filters are marked ▶.
    - A timeline with play/pause.
    - The export modal and a progress bar.
    - Drag-and-drop.
    - Press-and-hold to compare with the original (Space also compares for photos; for videos Space plays/pauses).
    - Click/drag to place the tilt-shift focus.
- Assets are loaded at runtime from `assets/filters` (`Assets::locate` also checks `$RETROGRAM_ASSETS`, the exe dir and the crate root) and looked up by relative path, e.g. `"amaro/map.png"`.

## How the originals were recovered (`ref/` → `extracted/`)

`ref/` holds four unpacked Instagram APKs (1.1.2, 4.2.2, 6.12.2, 7.1.0). They are read-only, so never modify them.

- **Shaders**: `libscrambler.so` (6.x/7.x), `libinstagram_jni.so` (4.x) and `libjni.so` (1.x) store each GLSL shader as a NUL-terminated string. The strings use a monoalphabetic substitution cipher, and the key is a 128-entry `u32` table in the same `.so` (`plain = table[cipher]`). See `src/extract/scrambler.rs`. The 60 decrypted 7.1.0 blobs are in alphabetical shader-name order, the same order as the plaintext `std::map` keys. Each name was checked against its uniforms.
- **The same table also scrambles API credentials** in those libs. The extractor only keeps strings that look like GLSL. Never decode, print or store the others, and never read `assets/api_key.txt`.
- **Macros**: the `FilterPreprocessor` macro bodies are plaintext in `libglcommon.so`.
- **Textures**: `.pkm` files are ETC1 (`src/extract/etc1.rs`) and are decoded to `.png` on extraction. Texture sizes: 256×1 = curve, 256×3 = per-channel curves (rows R,G,B, sampled at v = .16666/.5/.83333), 256×256 = 2D blend map (x = blend, y = base), 33×1089 = 3D cube.
- 1.x/4.x shaders can be decrypted the same way (with a different table offset) if older filter variants are wanted.

## Known approximations (search the code for `APPROX:`)

Some inputs were generated by Java or native code that isn't in the shaders:

- The Highlights/Shadows `splines` texture
- Blur radii for sharpen/shadows/structure
- The Lux CLAHE clip limit
- Structure's `localLaplacian` detail map
- The Color-tool swatch RGB vectors and their intensity scaling

Everything else is a direct port. If the decompiled Java (`classes.dex`) is ever analyzed, replace these first.

The camera emulation (`src/engine/camera.rs`) is not from Instagram, so it isn't a port. It follows Apple's TN2409 and the iOS "Cameras" reference. Its crop amounts, noise model and pre-iPhone 6 ISO ranges are `APPROX:` as well.

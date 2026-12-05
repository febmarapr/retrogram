//! "Misc → Camera": emulates what an old iPhone camera did to a picture *before* Instagram
//! saw it: the capture resolution, sensor noise (grain), and stabilization.
//!
//! Sources: Apple TN2409 ("Video stabilization modes") and the iOS Device Compatibility
//! "Cameras" reference. Those give the stabilization modes and which devices/formats support
//! them, plus the iPhone 6/6s ISO ranges and capture formats. Anything they don't give
//! (crop amounts, noise levels, pre-iPhone 6 ISO ranges) is marked `APPROX:`.
//!
//! - **Video stabilization** (iPhone 4S and later): translation is estimated between
//!   consecutive frames, the camera path is smoothed, and the frame is cropped and shifted
//!   to follow the smooth path. *Standard* is causal and low-latency. *Cinematic* (iPhone 6
//!   and later, 1080p formats) looks ahead about half a second, smooths harder and crops more.
//!   Apple: cinematic "reduces the field of view more" and "adds more latency".
//! - **Still image stabilization** (5s/6: digital multi-frame fusion; 6 Plus/6s Plus: optical
//!   plus digital): in low light this means less noise at the same brightness, so here it
//!   lowers the noise.

use super::frame::{Frame, quantize};
use rayon::prelude::*;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    IPhone3GS,
    IPhone4,
    IPhone4S,
    IPhone5,
    IPhone5s,
    IPhone6,
    IPhone6Plus,
    IPhone6s,
    IPhone6sPlus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StillStabilization {
    None,
    /// Low-light multi-frame fusion (5s, 6, 6s).
    Digital,
    /// Optical + digital (6 Plus, 6s Plus).
    Optical,
}

/// Back-camera capture characteristics.
#[derive(Clone, Copy, Debug)]
pub struct CameraSpec {
    pub still: (u32, u32),
    pub video: (u32, u32),
    pub video_fps: u32,
    pub iso: (f32, f32),
    pub standard_vis: bool,
    pub cinematic_vis: bool,
    pub still_stabilization: StillStabilization,
    /// APPROX: relative noise per unit gain (smaller, older pixels are noisier). Not in Apple's docs.
    pub noise: f32,
}

impl Device {
    pub const ALL: [Device; 9] = [
        Device::IPhone3GS,
        Device::IPhone4,
        Device::IPhone4S,
        Device::IPhone5,
        Device::IPhone5s,
        Device::IPhone6,
        Device::IPhone6Plus,
        Device::IPhone6s,
        Device::IPhone6sPlus,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Device::IPhone3GS => "iPhone 3GS",
            Device::IPhone4 => "iPhone 4",
            Device::IPhone4S => "iPhone 4S",
            Device::IPhone5 => "iPhone 5",
            Device::IPhone5s => "iPhone 5s",
            Device::IPhone6 => "iPhone 6",
            Device::IPhone6Plus => "iPhone 6 Plus",
            Device::IPhone6s => "iPhone 6s",
            Device::IPhone6sPlus => "iPhone 6s Plus",
        }
    }

    pub fn spec(self) -> CameraSpec {
        use StillStabilization::*;
        // (still, video, fps, ISO, standard VIS, cinematic VIS, still stab., noise)
        // ISO for 6/6 Plus (29–1856) and 6s (23–1472) is from Apple's Cameras reference;
        // APPROX: the older ISO ranges are typical EXIF values from those phones.
        // Standard stabilization arrived on the 4S (iOS 6), cinematic on the 6 (1080p only).
        let s = |still, video, video_fps, iso, standard_vis, cinematic_vis, ss, noise| CameraSpec {
            still,
            video,
            video_fps,
            iso,
            standard_vis,
            cinematic_vis,
            still_stabilization: ss,
            noise,
        };
        match self {
            Device::IPhone3GS => s(
                (2048, 1536),
                (640, 480),
                30,
                (70.0, 1000.0),
                false,
                false,
                None,
                1.6,
            ),
            Device::IPhone4 => s(
                (2592, 1936),
                (1280, 720),
                30,
                (80.0, 1000.0),
                false,
                false,
                None,
                1.45,
            ),
            Device::IPhone4S => s(
                (3264, 2448),
                (1920, 1080),
                30,
                (64.0, 800.0),
                true,
                false,
                None,
                1.2,
            ),
            Device::IPhone5 => s(
                (3264, 2448),
                (1920, 1080),
                30,
                (50.0, 3200.0),
                true,
                false,
                None,
                1.15,
            ),
            Device::IPhone5s => s(
                (3264, 2448),
                (1920, 1080),
                30,
                (32.0, 2000.0),
                true,
                false,
                Digital,
                1.0,
            ),
            Device::IPhone6 => s(
                (3264, 2448),
                (1920, 1080),
                60,
                (29.0, 1856.0),
                true,
                true,
                Digital,
                0.95,
            ),
            Device::IPhone6Plus => s(
                (3264, 2448),
                (1920, 1080),
                60,
                (29.0, 1856.0),
                true,
                true,
                Optical,
                0.95,
            ),
            Device::IPhone6s => s(
                (4032, 3024),
                (3840, 2160),
                30,
                (23.0, 1472.0),
                true,
                true,
                Digital,
                1.0,
            ),
            Device::IPhone6sPlus => s(
                (4032, 3024),
                (3840, 2160),
                30,
                (23.0, 1472.0),
                true,
                true,
                Optical,
                1.0,
            ),
        }
    }
}

impl CameraSpec {
    pub fn megapixels(&self) -> f32 {
        (self.still.0 * self.still.1) as f32 / 1e6
    }

    pub fn video_label(&self) -> String {
        let p = self.video.0.min(self.video.1);
        let p = if p == 2160 {
            "4K".to_string()
        } else {
            format!("{p}p")
        };
        format!("{p}{}", self.video_fps)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoStabilization {
    Off,
    Standard,
    Cinematic,
}

impl VideoStabilization {
    /// APPROX: Apple gives no numbers; these are the total field-of-view crop per axis.
    pub fn crop(self) -> f32 {
        match self {
            VideoStabilization::Off => 0.0,
            VideoStabilization::Standard => 0.10,
            VideoStabilization::Cinematic => 0.20,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraSettings {
    /// `None` disables the whole stage.
    pub device: Option<Device>,
    /// Downscale to the device's still / video capture size (then back up).
    pub resolution: bool,
    pub noise: bool,
    pub iso: f32,
    /// Photos: low-light still image stabilization, when the device has it.
    pub still_stabilization: bool,
    /// Videos: the stabilization mode (clamped to what the device supports).
    pub stabilization: VideoStabilization,
}

impl Default for CameraSettings {
    fn default() -> Self {
        CameraSettings {
            device: None,
            resolution: true,
            noise: true,
            iso: 200.0,
            still_stabilization: true,
            stabilization: VideoStabilization::Standard,
        }
    }
}

impl CameraSettings {
    /// The stabilization mode that will actually be used (like `activeVideoStabilizationMode`).
    pub fn active_stabilization(&self) -> VideoStabilization {
        let Some(d) = self.device else {
            return VideoStabilization::Off;
        };
        let spec = d.spec();
        match self.stabilization {
            VideoStabilization::Cinematic if spec.cinematic_vis => VideoStabilization::Cinematic,
            VideoStabilization::Cinematic | VideoStabilization::Standard if spec.standard_vis => {
                VideoStabilization::Standard
            }
            _ => VideoStabilization::Off,
        }
    }

    pub fn clamped_iso(&self) -> f32 {
        match self.device {
            Some(d) => {
                let (lo, hi) = d.spec().iso;
                self.iso.clamp(lo, hi)
            }
            None => self.iso,
        }
    }
}

/// The per-frame sensor stage: capture resolution + noise. `seed` varies the grain per video frame.
pub fn sensor(src: &Frame, cam: &CameraSettings, video: bool, seed: u64) -> Frame {
    let Some(device) = cam.device else {
        return src.clone();
    };
    let spec = device.spec();
    let (cw, ch) = if video { spec.video } else { spec.still };
    let capture_long = cw.max(ch) as usize;
    let long = src.w.max(src.h);

    // Sensor noise sigma (0..1 units), at capture resolution.
    // APPROX: shaped after a shot + read noise model with the phone's noise reduction folded
    // into the gain exponent; not measured from real devices.
    let mut sigma = 0.0;
    if cam.noise {
        let gain = (cam.clamped_iso() / spec.iso.0).max(1.0);
        sigma = 0.009 * spec.noise * gain.powf(0.42);
        if !video && cam.still_stabilization {
            sigma *= match spec.still_stabilization {
                StillStabilization::None => 1.0,
                StillStabilization::Digital => 0.7,
                StillStabilization::Optical => 0.5,
            };
        }
    }

    let downscale = cam.resolution && long > capture_long;
    let work = if downscale {
        src.fit_within(capture_long)
    } else {
        src.clone()
    };
    // A frame smaller than the capture size averages several sensor pixels per pixel.
    let k = (capture_long as f32 / work.w.max(work.h) as f32).max(1.0);
    let noisy = if sigma > 0.0 {
        add_noise(&work, sigma / k, seed)
    } else {
        work
    };
    if downscale {
        resize(&noisy, src.w, src.h)
    } else {
        noisy
    }
}

fn resize(f: &Frame, w: usize, h: usize) -> Frame {
    let img = image::DynamicImage::ImageRgb8(f.to_rgb_image());
    Frame::from_image(&img.resize_exact(
        w as u32,
        h as u32,
        image::imageops::FilterType::CatmullRom,
    ))
}

#[inline]
fn hash(mut x: u64) -> u64 {
    // splitmix64
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Two independent standard normal samples for a pixel.
#[inline]
fn gauss2(x: usize, y: usize, seed: u64) -> (f32, f32) {
    let h = hash(seed ^ ((y as u64) << 32 | x as u64).wrapping_mul(0x2545_F491_4F6C_DD1D));
    let u1 = ((h >> 40) as f32 + 0.5) / (1u64 << 24) as f32;
    let u2 = ((h & 0xFF_FFFF) as f32 + 0.5) / (1u64 << 24) as f32;
    let r = (-2.0 * u1.ln()).sqrt();
    let a = std::f32::consts::TAU * u2;
    (r * a.cos(), r * a.sin())
}

/// Fine luminance grain plus blotchy (half-resolution) chroma noise, strongest in the shadows,
/// fading out where the sensor clips.
fn add_noise(src: &Frame, sigma: f32, seed: u64) -> Frame {
    let (w, h) = (src.w, src.h);
    let (cw, chh) = (w.div_ceil(2) + 1, h.div_ceil(2) + 1);
    let chroma: Vec<(f32, f32)> = (0..cw * chh)
        .into_par_iter()
        .map(|i| gauss2(i % cw, i / cw, seed ^ 0xC0FFEE))
        .collect();
    let chroma_at = |x: usize, y: usize| {
        let (fx, fy) = (x as f32 * 0.5, y as f32 * 0.5);
        let (x0, y0) = (fx as usize, fy as usize);
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let g = |xx: usize, yy: usize| chroma[yy.min(chh - 1) * cw + xx.min(cw - 1)];
        let (a, b, c, d) = (g(x0, y0), g(x0 + 1, y0), g(x0, y0 + 1), g(x0 + 1, y0 + 1));
        let l = |p: f32, q: f32, r: f32, s: f32| {
            let top = p + (q - p) * tx;
            top + ((r + (s - r) * tx) - top) * ty
        };
        (l(a.0, b.0, c.0, d.0), l(a.1, b.1, c.1, d.1))
    };
    let mut px = vec![[0u8; 3]; w * h];
    px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let [r, g, b] = src.get(x, y);
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let clip = smooth(0.0, 0.04, luma) * (1.0 - smooth(0.97, 1.0, luma));
            let s = sigma * (0.55 + 0.65 * (1.0 - luma)) * (0.25 + 0.75 * clip);
            let (n, _) = gauss2(x, y, seed);
            let (cb, cr) = chroma_at(x, y);
            let (dl, dcb, dcr) = (n * s, cb * s * 0.5, cr * s * 0.5);
            // YCbCr (BT.601) offsets back to RGB.
            *out = quantize([
                r + dl + 1.402 * dcr,
                g + dl - 0.344_136 * dcb - 0.714_136 * dcr,
                b + dl + 1.772 * dcb,
            ]);
        }
    });
    Frame { w, h, px }
}

#[inline]
fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------------------------------------------------------------- video stabilization

/// Grayscale image at motion-estimation size.
struct Gray {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

const MOTION_EDGE: usize = 256;

impl Gray {
    fn from_frame(f: &Frame) -> (Gray, f32) {
        let scale = (MOTION_EDGE as f32 / f.w.max(f.h) as f32).min(1.0);
        let (w, h) = (
            ((f.w as f32 * scale) as usize).max(8),
            ((f.h as f32 * scale) as usize).max(8),
        );
        let (sx, sy) = (f.w as f32 / w as f32, f.h as f32 / h as f32);
        let v = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                // Box-average the source block.
                let (x0, x1) = (
                    (x as f32 * sx) as usize,
                    (((x + 1) as f32 * sx) as usize).min(f.w).max(1),
                );
                let (y0, y1) = (
                    (y as f32 * sy) as usize,
                    (((y + 1) as f32 * sy) as usize).min(f.h).max(1),
                );
                let mut sum = 0.0;
                let mut n = 0.0;
                for yy in y0..y1.max(y0 + 1) {
                    for xx in x0..x1.max(x0 + 1) {
                        let [r, g, b] = f.get(xx.min(f.w - 1), yy.min(f.h - 1));
                        sum += 0.299 * r + 0.587 * g + 0.114 * b;
                        n += 1.0;
                    }
                }
                sum / n
            })
            .collect();
        (Gray { w, h, v }, 1.0 / scale)
    }

    fn half(&self) -> Gray {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut v = vec![0.0; w * h];
        for y in 0..h {
            for x in 0..w {
                let g = |xx: usize, yy: usize| {
                    self.v[(yy.min(self.h - 1)) * self.w + xx.min(self.w - 1)]
                };
                v[y * w + x] = 0.25
                    * (g(2 * x, 2 * y)
                        + g(2 * x + 1, 2 * y)
                        + g(2 * x, 2 * y + 1)
                        + g(2 * x + 1, 2 * y + 1));
            }
        }
        Gray { w, h, v }
    }

    #[inline]
    fn at(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0.0, (self.w - 1) as f32);
        let y = y.clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let g = |xx: usize, yy: usize| self.v[yy * self.w + xx];
        let top = g(x0, y0) + (g(x1, y0) - g(x0, y0)) * tx;
        let bot = g(x0, y1) + (g(x1, y1) - g(x0, y1)) * tx;
        top + (bot - top) * ty
    }
}

/// Global translation `d` such that `cur(p + d) ≈ prev(p)` (how far the content moved),
/// by coarse-to-fine Lucas–Kanade on whole-image gradients.
fn estimate_translation(prev: &Gray, cur: &Gray) -> (f32, f32) {
    let mut pyr = vec![
        (prev.half().half(), cur.half().half()),
        (prev.half(), cur.half()),
    ];
    pyr.push((
        Gray {
            w: prev.w,
            h: prev.h,
            v: prev.v.clone(),
        },
        Gray {
            w: cur.w,
            h: cur.h,
            v: cur.v.clone(),
        },
    ));
    let mut d = (0.0f32, 0.0f32);
    for (level, (p, c)) in pyr.iter().enumerate() {
        if level > 0 {
            d = (d.0 * 2.0, d.1 * 2.0);
        }
        let margin = 2usize;
        for _ in 0..6 {
            let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
            for y in margin..p.h.saturating_sub(margin) {
                for x in margin..p.w.saturating_sub(margin) {
                    let (xf, yf) = (x as f32, y as f32);
                    let ix = 0.5 * (p.at(xf + 1.0, yf) - p.at(xf - 1.0, yf));
                    let iy = 0.5 * (p.at(xf, yf + 1.0) - p.at(xf, yf - 1.0));
                    let it = c.at(xf + d.0, yf + d.1) - p.at(xf, yf);
                    let (ix, iy, it) = (ix as f64, iy as f64, it as f64);
                    a11 += ix * ix;
                    a12 += ix * iy;
                    a22 += iy * iy;
                    b1 += ix * it;
                    b2 += iy * it;
                }
            }
            let det = a11 * a22 - a12 * a12;
            if det.abs() < 1e-9 {
                break;
            }
            let ux = -(a22 * b1 - a12 * b2) / det;
            let uy = -(-a12 * b1 + a11 * b2) / det;
            d = (d.0 + ux as f32, d.1 + uy as f32);
            if ux.abs() + uy.abs() < 0.01 {
                break;
            }
        }
    }
    d
}

/// Streaming stabilizer. Feed decoded frames in order with [`push`](Self::push); stabilized
/// frames come out in order (cinematic mode holds back ~0.5 s of frames), and
/// [`finish`](Self::finish) flushes the rest.
pub struct Stabilizer {
    mode: VideoStabilization,
    lookahead: usize,
    prev: Option<Gray>,
    /// Cumulative content position (full-resolution pixels).
    pos: (f32, f32),
    /// Causal smoothed path (standard mode).
    smooth: (f32, f32),
    /// Frames waiting for their future context, with their positions.
    queue: VecDeque<(Frame, (f32, f32))>,
    /// Positions of already-emitted frames (for the backward half of the window).
    history: VecDeque<(f32, f32)>,
}

impl Stabilizer {
    pub fn new(mode: VideoStabilization, fps: f64) -> Stabilizer {
        let lookahead = match mode {
            VideoStabilization::Cinematic => (fps * 0.5).round().max(1.0) as usize,
            _ => 0,
        };
        Stabilizer {
            mode,
            lookahead,
            prev: None,
            pos: (0.0, 0.0),
            smooth: (0.0, 0.0),
            queue: VecDeque::new(),
            history: VecDeque::new(),
        }
    }

    pub fn mode(&self) -> VideoStabilization {
        self.mode
    }

    pub fn push(&mut self, f: Frame) -> Vec<Frame> {
        if self.mode == VideoStabilization::Off {
            return vec![f];
        }
        let (g, scale) = Gray::from_frame(&f);
        if let Some(prev) = &self.prev {
            let (dx, dy) = estimate_translation(prev, &g);
            self.pos = (self.pos.0 + dx * scale, self.pos.1 + dy * scale);
        }
        self.prev = Some(g);
        let pos = self.pos;
        match self.mode {
            VideoStabilization::Standard => {
                // Causal exponential smoothing: low latency, gentler than cinematic.
                const ALPHA: f32 = 0.12;
                self.smooth.0 += ALPHA * (pos.0 - self.smooth.0);
                self.smooth.1 += ALPHA * (pos.1 - self.smooth.1);
                let (out, target) = warp(&f, pos, self.smooth, self.mode.crop());
                self.smooth = target; // follow the camera when the crop margin runs out
                vec![out]
            }
            _ => {
                self.queue.push_back((f, pos));
                let mut out = Vec::new();
                while self.queue.len() > self.lookahead {
                    out.push(self.emit());
                }
                out
            }
        }
    }

    pub fn finish(&mut self) -> Vec<Frame> {
        let mut out = Vec::new();
        while !self.queue.is_empty() {
            out.push(self.emit());
        }
        out
    }

    /// Cinematic: centered Gaussian average of the path over ±lookahead frames.
    fn emit(&mut self) -> Frame {
        let (f, pos) = self.queue.pop_front().expect("queue");
        let l = self.lookahead as f32;
        let sigma = (l / 2.0).max(1.0);
        let mut acc = (0.0, 0.0, 0.0);
        let mut add = |p: (f32, f32), k: f32| {
            let wgt = (-0.5 * (k / sigma).powi(2)).exp();
            acc = (acc.0 + p.0 * wgt, acc.1 + p.1 * wgt, acc.2 + wgt);
        };
        add(pos, 0.0);
        for (i, p) in self.history.iter().rev().enumerate() {
            add(*p, (i + 1) as f32);
        }
        for (i, (_, p)) in self.queue.iter().enumerate() {
            add(*p, (i + 1) as f32);
        }
        let smooth = (acc.0 / acc.2, acc.1 / acc.2);
        self.history.push_back(pos);
        while self.history.len() > self.lookahead {
            self.history.pop_front();
        }
        warp(&f, pos, smooth, self.mode.crop()).0
    }
}

/// Crop the frame by `crop` and shift the window so content at `pos` appears where the smooth
/// path `smooth` puts it. Returns the frame and the smooth position actually achieved (the
/// shift is clamped to the crop margin).
fn warp(f: &Frame, pos: (f32, f32), smooth: (f32, f32), crop: f32) -> (Frame, (f32, f32)) {
    let (w, h) = (f.w as f32, f.h as f32);
    let (mx, my) = (crop * 0.5 * w, crop * 0.5 * h);
    let dx = (pos.0 - smooth.0).clamp(-mx, mx);
    let dy = (pos.1 - smooth.1).clamp(-my, my);
    let k = 1.0 - crop;
    let out = f.map_pixels_xy(|x, y, _, _, _| {
        let sx = w * 0.5 + dx + (x as f32 + 0.5 - w * 0.5) * k;
        let sy = h * 0.5 + dy + (y as f32 + 0.5 - h * 0.5) * k;
        f.sample_px(sx, sy)
    });
    (out, (pos.0 - dx, pos.1 - dy))
}

/// The centered crop a stabilized video shows, for still previews of a paused video.
pub fn stabilization_crop(f: &Frame, mode: VideoStabilization) -> Frame {
    if mode == VideoStabilization::Off {
        return f.clone();
    }
    warp(f, (0.0, 0.0), (0.0, 0.0), mode.crop()).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(w: usize, h: usize, ox: f32, oy: f32) -> Frame {
        let px = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 - ox, (i / w) as f32 - oy);
                let v = 0.5
                    + 0.25 * (x * 0.11).sin() * (y * 0.07).cos()
                    + 0.2 * ((x + y) * 0.031).sin();
                quantize([v, v, v])
            })
            .collect();
        Frame { w, h, px }
    }

    #[test]
    fn recovers_translation() {
        let a = Gray::from_frame(&pattern(200, 120, 0.0, 0.0)).0;
        let b = Gray::from_frame(&pattern(200, 120, 3.0, -2.0)).0;
        let (dx, dy) = estimate_translation(&a, &b);
        assert!(
            (dx - 3.0).abs() < 0.3 && (dy + 2.0).abs() < 0.3,
            "{dx} {dy}"
        );
    }

    #[test]
    fn stabilizer_keeps_frame_count() {
        for mode in [VideoStabilization::Standard, VideoStabilization::Cinematic] {
            let mut s = Stabilizer::new(mode, 30.0);
            let mut n = 0;
            for i in 0..40 {
                n += s
                    .push(pattern(96, 64, (i as f32 * 1.3).sin() * 3.0, 0.0))
                    .len();
            }
            n += s.finish().len();
            assert_eq!(n, 40);
        }
    }

    #[test]
    fn stabilizer_reduces_shake() {
        // Handheld-style jitter: a slow pan plus fast shake.
        let offsets: Vec<(f32, f32)> = (0..60)
            .map(|i| {
                let t = i as f32;
                (
                    0.4 * t + 4.0 * (t * 1.7).sin() + 2.0 * (t * 3.1).cos(),
                    3.0 * (t * 2.3).sin(),
                )
            })
            .collect();
        let shake = |frames: &[Frame]| -> f32 {
            let g: Vec<Gray> = frames.iter().map(|f| Gray::from_frame(f).0).collect();
            let d: Vec<(f32, f32)> = g
                .windows(2)
                .map(|w| estimate_translation(&w[0], &w[1]))
                .collect();
            // Jerkiness: change in frame-to-frame motion (a steady pan scores zero).
            d.windows(2)
                .map(|w| (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs())
                .sum::<f32>()
                / d.len() as f32
        };
        let input: Vec<Frame> = offsets
            .iter()
            .map(|&(x, y)| pattern(240, 136, x, y))
            .collect();
        let before = shake(&input);
        for mode in [VideoStabilization::Standard, VideoStabilization::Cinematic] {
            let mut s = Stabilizer::new(mode, 30.0);
            let mut out: Vec<Frame> = input.iter().flat_map(|f| s.push(f.clone())).collect();
            out.extend(s.finish());
            let after = shake(&out);
            assert!(after < before * 0.6, "{mode:?}: {before} -> {after}");
        }
    }

    #[test]
    fn noise_is_deterministic_and_off_by_default() {
        let f = pattern(64, 48, 0.0, 0.0);
        let off = sensor(&f, &CameraSettings::default(), false, 1);
        assert_eq!(off.px, f.px);
        let cam = CameraSettings {
            device: Some(Device::IPhone4),
            iso: 800.0,
            ..Default::default()
        };
        let a = sensor(&f, &cam, false, 7);
        let b = sensor(&f, &cam, false, 7);
        assert_eq!(a.px, b.px);
        assert_ne!(a.px, f.px);
    }

    #[test]
    fn stabilization_support() {
        let mut c = CameraSettings {
            device: Some(Device::IPhone4),
            ..Default::default()
        };
        c.stabilization = VideoStabilization::Cinematic;
        assert_eq!(c.active_stabilization(), VideoStabilization::Off);
        c.device = Some(Device::IPhone5s);
        assert_eq!(c.active_stabilization(), VideoStabilization::Standard);
        c.device = Some(Device::IPhone6);
        assert_eq!(c.active_stabilization(), VideoStabilization::Cinematic);
    }
}

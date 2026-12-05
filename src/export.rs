//! Export quality presets for photos and videos.

use crate::video::{VideoQuality, fit_long_edge, fit_short_edge};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Original,
    High,
    Normal,
    Low,
    VeryLow,
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Preset::Original,
        Preset::High,
        Preset::Normal,
        Preset::Low,
        Preset::VeryLow,
        Preset::Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Original => "Original",
            Preset::High => "High",
            Preset::Normal => "Normal",
            Preset::Low => "Low",
            Preset::VeryLow => "Very low",
            Preset::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoFormat {
    Jpeg,
    Png,
}

/// Photo resolutions are long-edge limits; `None` keeps the original size.
pub const PHOTO_SIZES: [(Option<u32>, &str); 7] = [
    (None, "Original"),
    (Some(2048), "2048 px"),
    (Some(1080), "1080 px (Instagram)"),
    (Some(640), "640 px (classic Instagram)"),
    (Some(480), "480 px"),
    (Some(320), "320 px"),
    (Some(160), "160 px"),
];

/// Video resolutions are short-edge limits (1080p, 720p…); `None` keeps the original size.
pub const VIDEO_SIZES: [(Option<u32>, &str); 7] = [
    (None, "Original"),
    (Some(1080), "1080p"),
    (Some(720), "720p"),
    (Some(640), "640p (classic Instagram)"),
    (Some(480), "480p"),
    (Some(360), "360p"),
    (Some(240), "240p"),
];

/// Video bitrates offered in the Custom preset, in kbit/s.
pub const VIDEO_BITRATES: [u32; 9] = [12_000, 8_000, 5_000, 3_500, 2_500, 1_500, 1_000, 500, 250];

pub const AUDIO_BITRATES: [u32; 5] = [256, 192, 128, 96, 64];

#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    pub preset: Preset,
    // photo
    pub photo_size: Option<u32>,
    pub photo_format: PhotoFormat,
    pub jpeg_quality: u8,
    // video
    pub video_size: Option<u32>,
    pub video_quality: VideoQuality,
    pub audio_kbps: u32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        let mut o = ExportOptions {
            preset: Preset::Original,
            photo_size: None,
            photo_format: PhotoFormat::Jpeg,
            jpeg_quality: 95,
            video_size: None,
            video_quality: VideoQuality::Crf(18),
            audio_kbps: 192,
        };
        o.apply_preset(Preset::Original);
        o
    }
}

impl ExportOptions {
    /// Fill in the resolution / quality fields for a preset. `Custom` keeps the current values.
    pub fn apply_preset(&mut self, p: Preset) {
        self.preset = p;
        let (photo_size, jpeg_quality, video_size, video_quality, audio_kbps) = match p {
            Preset::Original => (None, 95, None, VideoQuality::Crf(18), 192),
            Preset::High => (
                Some(2048),
                92,
                Some(1080),
                VideoQuality::Bitrate(8_000),
                192,
            ),
            // Instagram's own targets: 1080 px photos, ~3.5 Mbit/s video.
            Preset::Normal => (Some(1080), 85, Some(720), VideoQuality::Bitrate(3_500), 128),
            Preset::Low => (Some(640), 70, Some(480), VideoQuality::Bitrate(1_000), 96),
            Preset::VeryLow => (Some(320), 40, Some(240), VideoQuality::Bitrate(250), 64),
            Preset::Custom => return,
        };
        self.photo_size = photo_size;
        self.jpeg_quality = jpeg_quality;
        self.video_size = video_size;
        self.video_quality = video_quality;
        self.audio_kbps = audio_kbps;
    }

    pub fn photo_dims(&self, w: u32, h: u32) -> (u32, u32) {
        match self.photo_size {
            None => (w, h),
            Some(edge) => {
                let scale = (edge as f64 / w.max(h) as f64).min(1.0);
                (
                    ((w as f64 * scale).round() as u32).max(1),
                    ((h as f64 * scale).round() as u32).max(1),
                )
            }
        }
    }

    pub fn video_dims(&self, w: u32, h: u32) -> (u32, u32) {
        fit_short_edge(w, h, self.video_size)
    }

    /// Rough output size in bytes for a video of `duration` seconds. `None` for constant-quality (CRF).
    pub fn estimate_video_bytes(&self, duration: f64, has_audio: bool) -> Option<f64> {
        let VideoQuality::Bitrate(v) = self.video_quality else {
            return None;
        };
        let a = if has_audio { self.audio_kbps } else { 0 };
        Some((v + a) as f64 * 1000.0 / 8.0 * duration)
    }
}

/// Thumbnail-size preview dims for the video player (keeps playback real-time).
pub fn preview_dims_video(w: u32, h: u32) -> (u32, u32) {
    fit_long_edge(w, h, 720)
}

pub fn format_bitrate(kbps: u32) -> String {
    if kbps >= 1000 {
        let m = kbps as f64 / 1000.0;
        if (m - m.round()).abs() < 1e-9 {
            format!("{m:.0} Mbps")
        } else {
            format!("{m:.1} Mbps")
        }
    } else {
        format!("{kbps} kbps")
    }
}

pub fn format_bytes(b: f64) -> String {
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.0} KB", b / 1e3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_set_quality() {
        let mut o = ExportOptions::default();
        o.apply_preset(Preset::Normal);
        assert_eq!(o.photo_dims(4000, 3000), (1080, 810));
        assert_eq!(o.video_dims(1920, 1080), (1280, 720));
        assert_eq!(o.video_quality, VideoQuality::Bitrate(3_500));
        o.video_quality = VideoQuality::Bitrate(2_500);
        o.apply_preset(Preset::Custom); // keeps manual choices
        assert_eq!(o.video_quality, VideoQuality::Bitrate(2_500));
    }

    #[test]
    fn size_estimate() {
        let mut o = ExportOptions::default();
        o.apply_preset(Preset::Custom);
        o.video_quality = VideoQuality::Bitrate(2_500);
        o.audio_kbps = 128;
        // (2500 + 128) kbit/s * 10 s / 8 = 3.285 MB
        let b = o.estimate_video_bytes(10.0, true).unwrap();
        assert!((b - 3_285_000.0).abs() < 1.0);
        assert_eq!(format_bitrate(2_500), "2.5 Mbps");
        assert_eq!(format_bitrate(8_000), "8 Mbps");
    }
}

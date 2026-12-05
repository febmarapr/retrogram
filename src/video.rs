//! Video I/O through the FFmpeg command-line tools.
//!
//! Frames move through pipes as raw `rgb24`. FFmpeg handles every container and codec
//! (H.264, HEVC, MOV, WebM…), applies the phone's rotation metadata on decode, and copies
//! the audio track through on export.
//!
//! FFmpeg is found via `$RETROGRAM_FFMPEG` (a folder or the `ffmpeg` executable), then `PATH`,
//! then the winget install locations. See [`Ffmpeg::locate`].

use crate::engine::Frame;
use anyhow::{Context, Result, anyhow, bail};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

pub const VIDEO_EXTS: [&str; 9] = [
    "mp4", "mov", "m4v", "webm", "mkv", "avi", "3gp", "wmv", "mpg",
];

pub fn is_video_path(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

#[derive(Clone, Debug)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Ffmpeg {
    pub fn locate() -> Option<Ffmpeg> {
        let exe = if cfg!(windows) { ".exe" } else { "" };
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(p) = std::env::var("RETROGRAM_FFMPEG") {
            let p = PathBuf::from(p);
            dirs.push(if p.is_file() {
                p.parent().map(Path::to_path_buf).unwrap_or_default()
            } else {
                p
            });
        }
        // Bare names resolve through PATH.
        dirs.push(PathBuf::new());
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let winget = Path::new(&local).join("Microsoft/WinGet");
            dirs.push(winget.join("Links"));
            // The package folder itself, for shells started before winget updated PATH.
            if let Ok(entries) = std::fs::read_dir(winget.join("Packages")) {
                for e in entries.flatten() {
                    if e.file_name().to_string_lossy().starts_with("Gyan.FFmpeg")
                        && let Ok(inner) = std::fs::read_dir(e.path())
                    {
                        dirs.extend(inner.flatten().map(|i| i.path().join("bin")));
                    }
                }
            }
        }
        if let Ok(cur) = std::env::current_exe()
            && let Some(d) = cur.parent()
        {
            dirs.push(d.to_path_buf());
        }
        dirs.into_iter().find_map(|d| {
            let ffmpeg = d.join(format!("ffmpeg{exe}"));
            let ffprobe = d.join(format!("ffprobe{exe}"));
            let ok = command(&ffmpeg)
                .arg("-version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            matches!(ok, Ok(s) if s.success()).then_some(Ffmpeg { ffmpeg, ffprobe })
        })
    }
}

/// A `Command` that never flashes a console window on Windows (the app is a GUI-subsystem binary).
fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    /// Display size, after applying rotation metadata.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    pub has_audio: bool,
}

impl VideoInfo {
    pub fn frame_count(&self) -> u64 {
        (self.duration * self.fps).round().max(1.0) as u64
    }
}

pub fn probe(ff: &Ffmpeg, path: &Path) -> Result<VideoInfo> {
    let out = command(&ff.ffprobe)
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .arg("stream=width,height,avg_frame_rate,r_frame_rate:stream_side_data=rotation:stream_tags=rotate:format=duration")
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(path)
        .output()
        .context("running ffprobe")?;
    if !out.status.success() {
        bail!("ffprobe: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |key: &str| {
        text.lines().find_map(|l| {
            l.strip_prefix(key)
                .and_then(|v| v.strip_prefix('='))
                .map(str::trim)
        })
    };
    let num = |key: &str| field(key).and_then(|v| v.parse::<f64>().ok());
    let rate = |key: &str| {
        field(key).and_then(|v| {
            let (n, d) = v.split_once('/')?;
            let (n, d) = (n.parse::<f64>().ok()?, d.parse::<f64>().ok()?);
            (d > 0.0 && n > 0.0).then_some(n / d)
        })
    };
    let (mut width, mut height) = (
        num("width").ok_or_else(|| anyhow!("no video stream found"))? as u32,
        num("height").unwrap_or(0.0) as u32,
    );
    let rotation = num("rotation").or_else(|| num("TAG:rotate")).unwrap_or(0.0);
    if (rotation.abs() as i64 / 90) % 2 == 1 {
        std::mem::swap(&mut width, &mut height);
    }
    let fps = rate("avg_frame_rate")
        .or_else(|| rate("r_frame_rate"))
        .unwrap_or(30.0)
        .clamp(1.0, 240.0);
    let duration = num("duration").unwrap_or(0.0);

    let audio = command(&ff.ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a",
            "-show_entries",
            "stream=index",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .context("running ffprobe")?;
    let has_audio = !String::from_utf8_lossy(&audio.stdout).trim().is_empty();
    Ok(VideoInfo {
        width,
        height,
        fps,
        duration,
        has_audio,
    })
}

/// Scale `(w, h)` so the *short* edge is at most `short_edge`, rounding to even numbers (H.264 needs them).
pub fn fit_short_edge(w: u32, h: u32, short_edge: Option<u32>) -> (u32, u32) {
    let short = w.min(h) as f64;
    let scale = match short_edge {
        Some(s) if (s as f64) < short => s as f64 / short,
        _ => 1.0,
    };
    let even = |v: f64| (((v * scale) / 2.0).round() as u32 * 2).max(2);
    (even(w as f64), even(h as f64))
}

/// Scale `(w, h)` so the *long* edge is at most `long_edge`, rounding to even numbers.
pub fn fit_long_edge(w: u32, h: u32, long_edge: u32) -> (u32, u32) {
    let long = w.max(h) as f64;
    let scale = (long_edge as f64 / long).min(1.0);
    let even = |v: f64| (((v * scale) / 2.0).round() as u32 * 2).max(2);
    (even(w as f64), even(h as f64))
}

/// Collects a child's stderr on a thread so errors can be reported and the pipe never fills up.
fn drain_stderr(child: &mut Child) -> Arc<Mutex<String>> {
    let buf = Arc::new(Mutex::new(String::new()));
    if let Some(mut err) = child.stderr.take() {
        let b = buf.clone();
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            *b.lock().unwrap() = s;
        });
    }
    buf
}

/// Streams decoded frames of a video at a fixed output size.
pub struct Decoder {
    child: Child,
    out: BufReader<ChildStdout>,
    pub width: u32,
    pub height: u32,
    stderr: Arc<Mutex<String>>,
}

impl Decoder {
    /// Decode from `start` seconds, scaled to `width`×`height` (which must match the display orientation).
    pub fn open(ff: &Ffmpeg, path: &Path, start: f64, width: u32, height: u32) -> Result<Decoder> {
        let mut child = command(&ff.ffmpeg)
            .args(["-v", "error", "-nostdin"])
            .args(["-ss", &format!("{:.3}", start.max(0.0))])
            .arg("-i")
            .arg(path)
            .args([
                "-an",
                "-sn",
                "-vf",
                &format!("scale={width}:{height}:flags=bicubic"),
            ])
            .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("starting ffmpeg")?;
        let stderr = drain_stderr(&mut child);
        let out = BufReader::with_capacity(1 << 20, child.stdout.take().unwrap());
        Ok(Decoder {
            child,
            out,
            width,
            height,
            stderr,
        })
    }

    /// The next frame, or `None` at the end of the stream.
    pub fn next_frame(&mut self) -> Result<Option<Frame>> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut raw = vec![0u8; w * h * 3];
        match self.out.read_exact(&mut raw) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                let _ = self.child.wait();
                let err = self.stderr.lock().unwrap().trim().to_string();
                if !err.is_empty() && err.to_lowercase().contains("error") {
                    bail!("ffmpeg: {err}");
                }
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
        let px = raw.as_chunks::<3>().0.to_vec();
        Ok(Some(Frame { w, h, px }))
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Grab a single frame at `time` seconds.
pub fn frame_at(ff: &Ffmpeg, path: &Path, time: f64, width: u32, height: u32) -> Result<Frame> {
    let mut d = Decoder::open(ff, path, time, width, height)?;
    match d.next_frame()? {
        Some(f) => Ok(f),
        // Seeking past the last keyframe can yield nothing; fall back to a little earlier.
        None if time > 0.5 => frame_at(ff, path, (time - 0.5).max(0.0), width, height),
        None => bail!("could not decode a frame"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VideoQuality {
    /// Constant-quality x264 (`-crf`); 18 is visually lossless.
    Crf(u8),
    /// Average bitrate in kbit/s.
    Bitrate(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct EncodeSettings {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub quality: VideoQuality,
    pub audio_kbps: u32,
}

/// Encodes raw frames to H.264/AAC MP4, muxing in the audio track of `audio_from` if it has one.
pub struct Encoder {
    child: Child,
    stdin: Option<ChildStdin>,
    stderr: Arc<Mutex<String>>,
}

impl Encoder {
    pub fn create(
        ff: &Ffmpeg,
        out: &Path,
        audio_from: &Path,
        s: &EncodeSettings,
    ) -> Result<Encoder> {
        let mut cmd = command(&ff.ffmpeg);
        cmd.args(["-v", "error", "-y"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
            .args(["-s", &format!("{}x{}", s.width, s.height)])
            .args(["-r", &format!("{:.5}", s.fps)])
            .args(["-i", "-"])
            .arg("-i")
            .arg(audio_from)
            .args(["-map", "0:v:0", "-map", "1:a:0?"])
            .args([
                "-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p",
            ]);
        match s.quality {
            VideoQuality::Crf(crf) => {
                cmd.args(["-crf", &crf.to_string()]);
            }
            VideoQuality::Bitrate(kbps) => {
                cmd.args(["-b:v", &format!("{kbps}k")])
                    .args(["-maxrate", &format!("{}k", kbps * 3 / 2)])
                    .args(["-bufsize", &format!("{}k", kbps * 2)]);
            }
        }
        cmd.args(["-c:a", "aac", "-b:a", &format!("{}k", s.audio_kbps)])
            .args(["-movflags", "+faststart", "-shortest"])
            .arg(out)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().context("starting ffmpeg")?;
        let stderr = drain_stderr(&mut child);
        let stdin = child.stdin.take();
        Ok(Encoder {
            child,
            stdin,
            stderr,
        })
    }

    pub fn write(&mut self, f: &Frame) -> Result<()> {
        let raw: Vec<u8> = f.px.iter().flatten().copied().collect();
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow!("encoder closed"))?;
        stdin.write_all(&raw).map_err(|e| {
            let err = self.stderr.lock().unwrap().trim().to_string();
            if err.is_empty() {
                anyhow!(e)
            } else {
                anyhow!("ffmpeg: {err}")
            }
        })
    }

    pub fn finish(mut self) -> Result<()> {
        drop(self.stdin.take());
        let status = self.child.wait()?;
        if !status.success() {
            // stderr is collected on another thread; give it a moment to land.
            std::thread::sleep(std::time::Duration::from_millis(50));
            bail!("ffmpeg failed: {}", self.stderr.lock().unwrap().trim());
        }
        Ok(())
    }

    /// Stop encoding and delete nothing; the caller removes the partial file.
    pub fn abort(mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_dimensions() {
        assert_eq!(fit_short_edge(1920, 1080, Some(720)), (1280, 720));
        assert_eq!(fit_short_edge(1080, 1920, Some(480)), (480, 854));
        assert_eq!(fit_short_edge(641, 361, None), (642, 362));
        assert_eq!(fit_short_edge(1280, 720, Some(1080)), (1280, 720)); // never upscales
        assert_eq!(fit_long_edge(1080, 1920, 720), (406, 720));
    }

    #[test]
    fn video_extensions() {
        assert!(is_video_path(Path::new("a/b/clip.MOV")));
        assert!(!is_video_path(Path::new("photo.jpg")));
    }
}

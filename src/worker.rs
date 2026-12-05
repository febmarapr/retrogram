//! Background rendering thread. The UI sends requests; previews (and video seeks) are
//! coalesced so dragging a slider renders only the latest state.
//!
//! Videos play on their own thread: it decodes at preview size, renders every frame with
//! the latest settings in VIDEO_MODE, and drops frames when rendering falls behind real time.

use anyhow::{Context, Result, bail};
use image::{DynamicImage, ImageDecoder, ImageReader};
use retrogram::assets::Assets;
use retrogram::engine::camera::{self, Stabilizer};
use retrogram::engine::pipeline::Generated;
use retrogram::engine::{FilterId, Frame, Media as RenderMedia, Settings, render};
use retrogram::export::{ExportOptions, preview_dims_video};
use retrogram::video::{self, Decoder, EncodeSettings, Encoder, Ffmpeg, VideoInfo};
use std::borrow::Cow;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Instagram's own upload size, used for the interactive photo preview.
pub const PREVIEW_EDGE: usize = 1080;
const THUMB_SIZE: u32 = 112;

pub enum Source {
    Path(PathBuf),
    Bytes { name: String, bytes: Vec<u8> },
}

pub enum Request {
    Load(Source),
    Preview {
        generation: u64,
        settings: Settings,
    },
    /// Show the video frame at `time` seconds.
    Seek {
        time: f64,
    },
    Play {
        from: f64,
    },
    Pause,
    Export {
        path: PathBuf,
        settings: Settings,
        options: ExportOptions,
    },
}

pub enum Response {
    Loaded {
        name: String,
        width: usize,
        height: usize,
        original: Frame,
        video: Option<VideoInfo>,
    },
    Thumbnails(Vec<(FilterId, Frame)>),
    Preview {
        generation: u64,
        frame: Frame,
        millis: f32,
    },
    /// A new base frame after a seek; a `Preview` of it follows.
    Seeked {
        time: f64,
        original: Frame,
    },
    PlaybackFrame {
        time: f64,
        original: Frame,
        frame: Frame,
        millis: f32,
    },
    PlaybackStopped {
        time: f64,
    },
    ExportProgress {
        done: u64,
        total: u64,
    },
    Exported {
        path: PathBuf,
        millis: f32,
        bytes: u64,
    },
    ExportCancelled,
    Error(String),
}

pub struct Worker {
    pub tx: Sender<Request>,
    pub rx: Receiver<Response>,
    /// Set to abort a running export.
    pub cancel_export: Arc<AtomicBool>,
}

type Repaint = Arc<dyn Fn() + Send + Sync>;

impl Worker {
    pub fn spawn(assets: Arc<Assets>, repaint: impl Fn() + Send + Sync + 'static) -> Worker {
        let (req_tx, req_rx) = channel::<Request>();
        let (resp_tx, resp_rx) = channel::<Response>();
        let repaint: Repaint = Arc::new(repaint);
        let cancel_export = Arc::new(AtomicBool::new(false));
        let cancel = cancel_export.clone();
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || {
                let mut state = State {
                    assets,
                    generated: Arc::new(Generated::new()),
                    ffmpeg: None,
                    media: None,
                    settings: Arc::new(Mutex::new(Settings::default())),
                    generation: 0,
                    playback: None,
                    tx: resp_tx,
                    repaint,
                    cancel,
                };
                while let Ok(first) = req_rx.recv() {
                    // Coalesce: run loads/exports/playback in order, but only the newest preview and seek.
                    let mut batch = vec![first];
                    batch.extend(req_rx.try_iter());
                    let last_preview = batch
                        .iter()
                        .rposition(|r| matches!(r, Request::Preview { .. }));
                    let last_seek = batch
                        .iter()
                        .rposition(|r| matches!(r, Request::Seek { .. }));
                    for (i, req) in batch.into_iter().enumerate() {
                        let superseded = match req {
                            Request::Preview { .. } => Some(i) != last_preview,
                            Request::Seek { .. } => Some(i) != last_seek,
                            _ => false,
                        };
                        if !superseded {
                            state.handle(req);
                        }
                    }
                }
                state.stop_playback();
            })
            .expect("spawn render thread");
        Worker {
            tx: req_tx,
            rx: resp_rx,
            cancel_export,
        }
    }
}

enum Media {
    Photo {
        full: Arc<Frame>,
        preview: Frame,
    },
    Video {
        path: PathBuf,
        info: VideoInfo,
        /// The decoded frame currently shown (at preview size).
        preview: Frame,
    },
}

struct Playback {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

struct State {
    assets: Arc<Assets>,
    generated: Arc<Generated>,
    ffmpeg: Option<Ffmpeg>,
    media: Option<Media>,
    /// Latest settings from the UI, shared with the playback thread.
    settings: Arc<Mutex<Settings>>,
    generation: u64,
    playback: Option<Playback>,
    tx: Sender<Response>,
    repaint: Repaint,
    cancel: Arc<AtomicBool>,
}

impl State {
    fn send(&self, r: Response) {
        let _ = self.tx.send(r);
        (self.repaint)();
    }

    fn error(&self, e: anyhow::Error) {
        self.send(Response::Error(format!("{e:#}")));
    }

    fn ffmpeg_in(slot: &mut Option<Ffmpeg>) -> Result<Ffmpeg> {
        if slot.is_none() {
            *slot = Ffmpeg::locate();
        }
        slot.clone().context(
            "FFmpeg was not found, so videos can't be opened. Install it with \
             `winget install Gyan.FFmpeg` (or put ffmpeg/ffprobe on PATH, or set RETROGRAM_FFMPEG) \
             and try again.",
        )
    }

    fn is_video(&self) -> bool {
        matches!(self.media, Some(Media::Video { .. }))
    }

    fn handle(&mut self, req: Request) {
        match req {
            Request::Load(src) => {
                self.stop_playback();
                if let Err(e) = self.load(src) {
                    self.error(e);
                }
            }
            Request::Preview {
                generation,
                settings,
            } => {
                self.generation = generation;
                *self.settings.lock().unwrap() = settings;
                // While a video plays, the playback thread picks the new settings up itself.
                if self.playback.is_none() {
                    self.render_preview();
                }
            }
            Request::Seek { time } => {
                if let Err(e) = self.seek(time) {
                    self.error(e);
                }
            }
            Request::Play { from } => {
                self.stop_playback();
                self.play(from);
            }
            Request::Pause => self.stop_playback(),
            Request::Export {
                path,
                settings,
                options,
            } => self.export(path, settings, options),
        }
    }

    fn load(&mut self, src: Source) -> Result<()> {
        if let Source::Path(p) = &src
            && video::is_video_path(p)
        {
            return self.load_video(p);
        }
        let (name, img) = decode(src)?;
        let full = Frame::from_image(&img);
        let preview = full.fit_within(PREVIEW_EDGE);
        self.send(Response::Loaded {
            name,
            width: full.w,
            height: full.h,
            original: preview.clone(),
            video: None,
        });
        self.media = Some(Media::Photo {
            full: Arc::new(full),
            preview,
        });
        self.send_thumbnails(false);
        Ok(())
    }

    fn load_video(&mut self, path: &Path) -> Result<()> {
        let ff = Self::ffmpeg_in(&mut self.ffmpeg)?;
        let info =
            video::probe(&ff, path).with_context(|| format!("reading {}", path.display()))?;
        let (pw, ph) = preview_dims_video(info.width, info.height);
        let first = video::frame_at(&ff, path, 0.0, pw, ph)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.send(Response::Loaded {
            name,
            width: info.width as usize,
            height: info.height as usize,
            original: first.clone(),
            video: Some(info.clone()),
        });
        self.media = Some(Media::Video {
            path: path.to_path_buf(),
            info,
            preview: first,
        });
        self.send_thumbnails(true);
        Ok(())
    }

    fn base_frame(&self) -> Option<&Frame> {
        match self.media.as_ref()? {
            Media::Photo { preview, .. } | Media::Video { preview, .. } => Some(preview),
        }
    }

    fn render_preview(&self) {
        let Some(src) = self.base_frame() else { return };
        let settings = self.settings.lock().unwrap().clone();
        let start = Instant::now();
        let (src, media) = if self.is_video() {
            // A paused video shows the stabilized framing (the crop) without the motion.
            let mode = settings.camera.active_stabilization();
            (
                Cow::Owned(camera::stabilization_crop(src, mode)),
                RenderMedia::Video { frame: 0 },
            )
        } else {
            (Cow::Borrowed(src), RenderMedia::Photo)
        };
        match render(&src, &settings, &self.assets, &self.generated, media) {
            Ok(frame) => self.send(Response::Preview {
                generation: self.generation,
                frame,
                millis: start.elapsed().as_secs_f32() * 1000.0,
            }),
            Err(e) => self.error(e),
        }
    }

    fn seek(&mut self, time: f64) -> Result<()> {
        let Some(Media::Video { path, preview, .. }) = &self.media else {
            return Ok(());
        };
        let ff = Self::ffmpeg_in(&mut self.ffmpeg)?;
        let (path, w, h) = (path.clone(), preview.w as u32, preview.h as u32);
        let frame = video::frame_at(&ff, &path, time, w, h)?;
        if let Some(Media::Video { preview, .. }) = &mut self.media {
            *preview = frame.clone();
        }
        self.send(Response::Seeked {
            time,
            original: frame,
        });
        self.render_preview();
        Ok(())
    }

    fn send_thumbnails(&self, video: bool) {
        let Some(base) = self.base_frame() else {
            return;
        };
        let thumb = base.square_thumbnail(THUMB_SIZE);
        let list = FilterId::ALL
            .iter()
            .filter_map(|&id| {
                let st = Settings {
                    filter: id,
                    ..Settings::default()
                };
                let media = if video {
                    RenderMedia::Video { frame: 0 }
                } else {
                    RenderMedia::Photo
                };
                render(&thumb, &st, &self.assets, &self.generated, media)
                    .ok()
                    .map(|f| (id, f))
            })
            .collect();
        self.send(Response::Thumbnails(list));
    }

    fn stop_playback(&mut self) {
        if let Some(p) = self.playback.take() {
            p.stop.store(true, Ordering::Relaxed);
            let _ = p.thread.join();
        }
    }

    fn play(&mut self, from: f64) {
        let Some(Media::Video {
            path,
            info,
            preview,
        }) = &self.media
        else {
            return;
        };
        let ff = match Self::ffmpeg_in(&mut self.ffmpeg) {
            Ok(ff) => ff,
            Err(e) => return self.error(e),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = PlayCtx {
            ff,
            path: path.clone(),
            info: info.clone(),
            size: (preview.w as u32, preview.h as u32),
            assets: self.assets.clone(),
            generated: self.generated.clone(),
            settings: self.settings.clone(),
            stop: stop.clone(),
            tx: self.tx.clone(),
            repaint: self.repaint.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("playback".into())
            .spawn(move || ctx.run(from))
            .expect("spawn playback thread");
        self.playback = Some(Playback { stop, thread });
    }

    fn export(&mut self, path: PathBuf, settings: Settings, options: ExportOptions) {
        let Some(media) = &self.media else { return };
        self.cancel.store(false, Ordering::Relaxed);
        let (assets, generated, tx, repaint, cancel) = (
            self.assets.clone(),
            self.generated.clone(),
            self.tx.clone(),
            self.repaint.clone(),
            self.cancel.clone(),
        );
        // Full-resolution renders take a while; keep them off the preview thread.
        let job: Box<dyn FnOnce() -> Result<bool> + Send> = match media {
            Media::Photo { full, .. } => {
                let full = full.clone();
                let path = path.clone();
                Box::new(move || {
                    export_photo(&full, &settings, &assets, &generated, &path, &options)?;
                    Ok(true)
                })
            }
            Media::Video {
                path: src, info, ..
            } => {
                let ff = match Self::ffmpeg_in(&mut self.ffmpeg) {
                    Ok(ff) => ff,
                    Err(e) => return self.error(e),
                };
                let job = VideoExport {
                    ff,
                    src: src.clone(),
                    out: path.clone(),
                    info: info.clone(),
                    settings,
                    options,
                    assets,
                    generated,
                    tx: tx.clone(),
                    repaint: repaint.clone(),
                    cancel,
                };
                Box::new(move || job.run())
            }
        };
        std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let start = Instant::now();
                let resp = match job() {
                    Ok(true) => Response::Exported {
                        bytes: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
                        path,
                        millis: start.elapsed().as_secs_f32() * 1000.0,
                    },
                    Ok(false) => {
                        let _ = std::fs::remove_file(&path);
                        Response::ExportCancelled
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&path);
                        Response::Error(format!("export failed: {e:#}"))
                    }
                };
                let _ = tx.send(resp);
                repaint();
            })
            .expect("spawn export thread");
    }
}

struct PlayCtx {
    ff: Ffmpeg,
    path: PathBuf,
    info: VideoInfo,
    size: (u32, u32),
    assets: Arc<Assets>,
    generated: Arc<Generated>,
    settings: Arc<Mutex<Settings>>,
    stop: Arc<AtomicBool>,
    tx: Sender<Response>,
    repaint: Repaint,
}

impl PlayCtx {
    fn send(&self, r: Response) {
        let _ = self.tx.send(r);
        (self.repaint)();
    }

    /// Plays from `from`, looping like Instagram's feed, until stopped.
    fn run(self, mut from: f64) {
        let fps = self.info.fps;
        let mut time = from;
        'outer: while !self.stop.load(Ordering::Relaxed) {
            let mut dec = match Decoder::open(&self.ff, &self.path, from, self.size.0, self.size.1)
            {
                Ok(d) => d,
                Err(e) => {
                    self.send(Response::Error(format!("{e:#}")));
                    break;
                }
            };
            let clock = Instant::now();
            let mut stab: Option<Stabilizer> = None;
            let (mut decoded, mut shown) = (0u64, 0u64);
            let mut ended = false;
            while !ended {
                if self.stop.load(Ordering::Relaxed) {
                    break 'outer;
                }
                let st = self.settings.lock().unwrap().clone();
                // (Re)build the stabilizer when its mode changes mid-playback.
                let mode = st.camera.active_stabilization();
                if stab.as_ref().map(Stabilizer::mode) != Some(mode) {
                    stab = Some(Stabilizer::new(mode, fps));
                }
                let stab = stab.as_mut().unwrap();
                let ready = match dec.next_frame() {
                    Ok(Some(f)) => {
                        decoded += 1;
                        stab.push(f)
                    }
                    Ok(None) => {
                        ended = true;
                        stab.finish()
                    }
                    Err(e) => {
                        self.send(Response::Error(format!("{e:#}")));
                        break 'outer;
                    }
                };
                for frame in ready {
                    let i = shown;
                    shown += 1;
                    let due = Duration::from_secs_f64(i as f64 / fps);
                    time = from + i as f64 / fps;
                    // Behind by more than a frame: drop this one to catch up.
                    if clock.elapsed() > due + Duration::from_secs_f64(1.0 / fps) {
                        continue;
                    }
                    let start = Instant::now();
                    let media = RenderMedia::Video {
                        frame: (time * fps).round() as u64,
                    };
                    let rendered = match render(&frame, &st, &self.assets, &self.generated, media) {
                        Ok(r) => r,
                        Err(e) => {
                            self.send(Response::Error(format!("{e:#}")));
                            break 'outer;
                        }
                    };
                    let millis = start.elapsed().as_secs_f32() * 1000.0;
                    if let Some(wait) = due.checked_sub(clock.elapsed()) {
                        std::thread::sleep(wait);
                    }
                    self.send(Response::PlaybackFrame {
                        time,
                        original: frame,
                        frame: rendered,
                        millis,
                    });
                }
            }
            if decoded == 0 && from == 0.0 {
                break; // nothing decodable; don't spin
            }
            from = 0.0;
        }
        self.send(Response::PlaybackStopped { time });
    }
}

struct VideoExport {
    ff: Ffmpeg,
    src: PathBuf,
    out: PathBuf,
    info: VideoInfo,
    settings: Settings,
    options: ExportOptions,
    assets: Arc<Assets>,
    generated: Arc<Generated>,
    tx: Sender<Response>,
    repaint: Repaint,
    cancel: Arc<AtomicBool>,
}

impl VideoExport {
    /// Decode → render (VIDEO_MODE) → encode. `Ok(false)` if cancelled.
    fn run(self) -> Result<bool> {
        let (w, h) = self.options.video_dims(self.info.width, self.info.height);
        let total = self.info.frame_count();
        let mut dec = Decoder::open(&self.ff, &self.src, 0.0, w, h)?;
        let enc_settings = EncodeSettings {
            width: w,
            height: h,
            fps: self.info.fps,
            quality: self.options.video_quality.clone(),
            audio_kbps: self.options.audio_kbps,
        };
        let mut enc = Encoder::create(&self.ff, &self.out, &self.src, &enc_settings)?;
        let mut stab = Stabilizer::new(self.settings.camera.active_stabilization(), self.info.fps);
        let mut done = 0u64;
        let mut last_report = Instant::now();
        let mut ended = false;
        while !ended {
            if self.cancel.load(Ordering::Relaxed) {
                enc.abort();
                return Ok(false);
            }
            // Decode → stabilize (stateful, may hold frames back) → render → encode.
            let ready = match dec.next_frame()? {
                Some(frame) => stab.push(frame),
                None => {
                    ended = true;
                    stab.finish()
                }
            };
            for frame in ready {
                let media = RenderMedia::Video { frame: done };
                let out = render(&frame, &self.settings, &self.assets, &self.generated, media)?;
                if let Err(e) = enc.write(&out) {
                    enc.abort();
                    return Err(e);
                }
                done += 1;
            }
            if last_report.elapsed() > Duration::from_millis(100) {
                last_report = Instant::now();
                let _ = self.tx.send(Response::ExportProgress {
                    done,
                    total: total.max(done),
                });
                (self.repaint)();
            }
        }
        if done == 0 {
            enc.abort();
            bail!("the video has no decodable frames");
        }
        enc.finish()?;
        Ok(true)
    }
}

fn decode(src: Source) -> Result<(String, DynamicImage)> {
    let (name, reader) = match src {
        Source::Path(p) => {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let bytes = std::fs::read(&p).with_context(|| format!("reading {}", p.display()))?;
            (name, ImageReader::new(Cursor::new(bytes)))
        }
        Source::Bytes { name, bytes } => (name, ImageReader::new(Cursor::new(bytes))),
    };
    let mut decoder = reader
        .with_guessed_format()?
        .into_decoder()
        .context("unsupported file: not an image (videos must be opened from a file on disk)")?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok((name, img))
}

fn export_photo(
    full: &Frame,
    st: &Settings,
    assets: &Assets,
    generated: &Generated,
    path: &Path,
    options: &ExportOptions,
) -> Result<()> {
    let src = match options.photo_size {
        Some(edge) => full.fit_within(edge as usize),
        None => full.clone(),
    };
    let out = render(&src, st, assets, generated, RenderMedia::Photo)?.to_rgb_image();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "jpg" || ext == "jpeg" {
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        image::codecs::jpeg::JpegEncoder::new_with_quality(
            file,
            options.jpeg_quality.clamp(1, 100),
        )
        .encode_image(&out)?;
    } else {
        out.save(path)?;
    }
    Ok(())
}

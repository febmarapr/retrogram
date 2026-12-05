//! Background rendering thread. The UI sends requests; previews are coalesced so
//! dragging a slider renders only the latest state.

use anyhow::{Context, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};
use retrogram::assets::Assets;
use retrogram::engine::pipeline::Generated;
use retrogram::engine::{FilterId, Frame, Settings, render};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

/// Instagram's own upload size, used for the interactive preview.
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
    Export {
        path: PathBuf,
        settings: Settings,
        max_edge: Option<usize>,
    },
}

pub enum Response {
    Loaded {
        name: String,
        width: usize,
        height: usize,
        original: Frame,
    },
    Thumbnails(Vec<(FilterId, Frame)>),
    Preview {
        generation: u64,
        frame: Frame,
        millis: f32,
    },
    Exported {
        path: PathBuf,
        millis: f32,
    },
    Error(String),
}

pub struct Worker {
    pub tx: Sender<Request>,
    pub rx: Receiver<Response>,
}

impl Worker {
    pub fn spawn(assets: Arc<Assets>, repaint: impl Fn() + Send + Sync + 'static) -> Worker {
        let (req_tx, req_rx) = channel::<Request>();
        let (resp_tx, resp_rx) = channel::<Response>();
        let repaint = Arc::new(repaint);
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || {
                let mut state = State {
                    assets,
                    generated: Arc::new(Generated::new()),
                    full: None,
                    preview: None,
                };
                while let Ok(first) = req_rx.recv() {
                    // Coalesce: run every load/export in order, but only the newest preview.
                    let mut batch = vec![first];
                    batch.extend(req_rx.try_iter());
                    let latest_preview = batch
                        .iter()
                        .rposition(|r| matches!(r, Request::Preview { .. }));
                    for (i, req) in batch.into_iter().enumerate() {
                        if matches!(req, Request::Preview { .. }) && Some(i) != latest_preview {
                            continue;
                        }
                        for resp in state.handle(req, &resp_tx, &repaint) {
                            let _ = resp_tx.send(resp);
                            repaint();
                        }
                    }
                }
            })
            .expect("spawn render thread");
        Worker {
            tx: req_tx,
            rx: resp_rx,
        }
    }
}

struct State {
    assets: Arc<Assets>,
    generated: Arc<Generated>,
    full: Option<Arc<Frame>>,
    preview: Option<Frame>,
}

impl State {
    fn handle(
        &mut self,
        req: Request,
        tx: &Sender<Response>,
        repaint: &Arc<impl Fn() + Send + Sync + 'static>,
    ) -> Vec<Response> {
        match req {
            Request::Load(src) => match decode(src) {
                Ok((name, img)) => {
                    let full = Frame::from_image(&img);
                    let preview = full.fit_within(PREVIEW_EDGE);
                    let loaded = Response::Loaded {
                        name,
                        width: full.w,
                        height: full.h,
                        original: preview.clone(),
                    };
                    let thumbs = self.thumbnails(&full);
                    self.full = Some(Arc::new(full));
                    self.preview = Some(preview);
                    vec![loaded, thumbs]
                }
                Err(e) => vec![Response::Error(format!("{e:#}"))],
            },
            Request::Preview {
                generation,
                settings,
            } => {
                let Some(src) = &self.preview else {
                    return vec![];
                };
                let start = Instant::now();
                match render(src, &settings, &self.assets, &self.generated) {
                    Ok(frame) => vec![Response::Preview {
                        generation,
                        frame,
                        millis: start.elapsed().as_secs_f32() * 1000.0,
                    }],
                    Err(e) => vec![Response::Error(format!("{e:#}"))],
                }
            }
            Request::Export {
                path,
                settings,
                max_edge,
            } => {
                // Full-resolution renders can take a moment; do them off the preview thread.
                let Some(full) = self.full.clone() else {
                    return vec![];
                };
                let (assets, generated, tx, repaint) = (
                    self.assets.clone(),
                    self.generated.clone(),
                    tx.clone(),
                    repaint.clone(),
                );
                std::thread::spawn(move || {
                    let start = Instant::now();
                    let resp = match export(&full, &settings, &assets, &generated, &path, max_edge)
                    {
                        Ok(()) => Response::Exported {
                            path,
                            millis: start.elapsed().as_secs_f32() * 1000.0,
                        },
                        Err(e) => Response::Error(format!("export failed: {e:#}")),
                    };
                    let _ = tx.send(resp);
                    repaint();
                });
                vec![]
            }
        }
    }

    fn thumbnails(&self, full: &Frame) -> Response {
        let thumb = full.square_thumbnail(THUMB_SIZE);
        let list = FilterId::ALL
            .iter()
            .filter_map(|&id| {
                let st = Settings {
                    filter: id,
                    ..Settings::default()
                };
                render(&thumb, &st, &self.assets, &self.generated)
                    .ok()
                    .map(|f| (id, f))
            })
            .collect();
        Response::Thumbnails(list)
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
        .context("unsupported image format")?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok((name, img))
}

fn export(
    full: &Frame,
    st: &Settings,
    assets: &Assets,
    generated: &Generated,
    path: &PathBuf,
    max_edge: Option<usize>,
) -> Result<()> {
    let src = match max_edge {
        Some(edge) => full.fit_within(edge),
        None => full.clone(),
    };
    let out = render(&src, st, assets, generated)?.to_rgb_image();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "jpg" || ext == "jpeg" {
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        image::codecs::jpeg::JpegEncoder::new_with_quality(file, 95).encode_image(&out)?;
    } else {
        out.save(path)?;
    }
    Ok(())
}

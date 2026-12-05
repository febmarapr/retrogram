use crate::worker::{Request, Response, Source, Worker};
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, FontId, Key, Layout, Pos2, Rect, RichText, Sense,
    Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use retrogram::assets::Assets;
use retrogram::engine::camera::{Device, StillStabilization, VideoStabilization};
use retrogram::engine::{FilterId, Frame, Settings, TiltMode, TintColor};
use retrogram::export::{
    AUDIO_BITRATES, ExportOptions, PHOTO_SIZES, PhotoFormat, Preset, VIDEO_BITRATES, VIDEO_SIZES,
    format_bitrate, format_bytes,
};
use retrogram::video::{VIDEO_EXTS, VideoInfo, VideoQuality};
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

const IMAGE_EXTS: [&str; 9] = [
    "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "gif", "jfif",
];

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Filter,
    Edit,
    Misc,
}

pub struct RetrogramApp {
    worker: Option<Worker>,
    startup_error: Option<String>,

    settings: Settings,
    last_sent: Option<Settings>,
    generation: u64,
    shown_generation: u64,

    image_name: Option<String>,
    image_dims: (usize, usize),
    original_tex: Option<TextureHandle>,
    preview_tex: Option<TextureHandle>,
    thumbs: HashMap<FilterId, TextureHandle>,

    /// Set when the open file is a video.
    video: Option<VideoInfo>,
    /// Playhead in seconds.
    time: f64,
    playing: bool,

    tab: Tab,
    export_options: ExportOptions,
    export_dialog_open: bool,
    /// `Some` while an export runs: (frames done, total) for a video, (0, 0) for a photo.
    export_progress: Option<(u64, u64)>,
    status: String,
    error: Option<String>,
    render_ms: f32,
    loading: bool,
}

impl RetrogramApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let (worker, startup_error) = match Assets::load_default() {
            Ok(assets) => (
                Some(Worker::spawn(Arc::new(assets), move || {
                    ctx.request_repaint()
                })),
                None,
            ),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        let mut app = RetrogramApp {
            worker,
            startup_error,
            settings: Settings::default(),
            last_sent: None,
            generation: 0,
            shown_generation: 0,
            image_name: None,
            image_dims: (0, 0),
            original_tex: None,
            preview_tex: None,
            thumbs: HashMap::new(),
            video: None,
            time: 0.0,
            playing: false,
            tab: Tab::Filter,
            export_options: ExportOptions::default(),
            export_dialog_open: false,
            export_progress: None,
            status: "Drop a photo or video to start".into(),
            error: None,
            render_ms: 0.0,
            loading: false,
        };
        if let Some(p) = initial {
            app.open(Source::Path(p));
        }
        app
    }

    fn send(&self, req: Request) {
        if let Some(w) = &self.worker {
            let _ = w.tx.send(req);
        }
    }

    fn open(&mut self, src: Source) {
        self.loading = true;
        self.playing = false;
        self.error = None;
        self.status = "Loading…".into();
        self.send(Request::Load(src));
    }

    fn open_dialog(&mut self) {
        let all: Vec<&str> = IMAGE_EXTS
            .iter()
            .chain(VIDEO_EXTS.iter())
            .copied()
            .collect();
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Photos and videos", &all)
            .add_filter("Photos", &IMAGE_EXTS)
            .add_filter("Videos", &VIDEO_EXTS)
            .pick_file()
        {
            self.open(Source::Path(path));
        }
    }

    fn open_export_dialog(&mut self) {
        if self.image_name.is_some() && self.export_progress.is_none() {
            self.export_dialog_open = true;
        }
    }

    /// Asks for the output file, then starts the export with the chosen options.
    fn start_export(&mut self) {
        let stem = self
            .image_name
            .as_deref()
            .and_then(|n| std::path::Path::new(n).file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "photo".into());
        let filter = self
            .settings
            .filter
            .name()
            .to_lowercase()
            .replace([' ', '-'], "");
        let dialog = rfd::FileDialog::new();
        let dialog = if self.video.is_some() {
            dialog
                .add_filter("MP4 video", &["mp4"])
                .set_file_name(format!("{stem}_{filter}.mp4"))
        } else if self.export_options.photo_format == PhotoFormat::Png {
            dialog
                .add_filter("PNG", &["png"])
                .add_filter("JPEG", &["jpg", "jpeg"])
                .set_file_name(format!("{stem}_{filter}.png"))
        } else {
            dialog
                .add_filter("JPEG", &["jpg", "jpeg"])
                .add_filter("PNG", &["png"])
                .set_file_name(format!("{stem}_{filter}.jpg"))
        };
        let Some(path) = dialog.save_file() else {
            return;
        };
        if self.playing {
            self.toggle_play(); // free the CPU for the export
        }
        self.status = format!("Exporting {}…", path.display());
        self.export_progress = Some((0, 0));
        self.send(Request::Export {
            path,
            settings: self.settings.clone(),
            options: self.export_options.clone(),
        });
    }

    fn cancel_export(&mut self) {
        if let Some(w) = &self.worker {
            w.cancel_export.store(true, Ordering::Relaxed);
        }
    }

    fn toggle_play(&mut self) {
        let Some(info) = &self.video else { return };
        if self.playing {
            self.playing = false;
            self.send(Request::Pause);
        } else {
            let at_end = self.time >= info.duration - 1.5 / info.fps;
            let from = if at_end { 0.0 } else { self.time };
            self.playing = true;
            self.send(Request::Play { from });
        }
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.worker else { return };
        let responses: Vec<Response> = w.rx.try_iter().collect();
        for resp in responses {
            match resp {
                Response::Loaded {
                    name,
                    width,
                    height,
                    original,
                    video,
                } => {
                    self.loading = false;
                    self.image_dims = (width, height);
                    self.status = match &video {
                        Some(v) => format!(
                            "{name}  ·  {width}×{height}  ·  {}  ·  {:.2} fps{}",
                            format_time(v.duration),
                            v.fps,
                            if v.has_audio { "" } else { "  ·  no audio" }
                        ),
                        None => format!("{name}  ·  {width}×{height}"),
                    };
                    self.image_name = Some(name);
                    self.video = video;
                    self.time = 0.0;
                    self.playing = false;
                    set_texture(ctx, &mut self.original_tex, "original", &original);
                    self.preview_tex = None;
                    self.thumbs.clear();
                    self.settings = Settings::default();
                    self.last_sent = None;
                }
                Response::Thumbnails(list) => {
                    for (id, frame) in list {
                        let tex = ctx.load_texture(
                            format!("thumb-{}", id.name()),
                            to_color_image(&frame),
                            TextureOptions::LINEAR,
                        );
                        self.thumbs.insert(id, tex);
                    }
                }
                Response::Preview {
                    generation,
                    frame,
                    millis,
                } => {
                    if generation < self.shown_generation {
                        continue;
                    }
                    self.shown_generation = generation;
                    self.render_ms = millis;
                    set_texture(ctx, &mut self.preview_tex, "preview", &frame);
                }
                Response::Seeked { time, original } => {
                    self.time = time;
                    set_texture(ctx, &mut self.original_tex, "original", &original);
                }
                Response::PlaybackFrame {
                    time,
                    original,
                    frame,
                    millis,
                } => {
                    self.time = time;
                    self.render_ms = millis;
                    set_texture(ctx, &mut self.original_tex, "original", &original);
                    set_texture(ctx, &mut self.preview_tex, "preview", &frame);
                }
                Response::PlaybackStopped { time } => {
                    // Ignore the stop that precedes a restart or a newly opened file.
                    if !self.playing && !self.loading {
                        self.time = time;
                        // Make the paused frame the base for slider edits.
                        self.send(Request::Seek { time });
                    }
                }
                Response::ExportProgress { done, total } => {
                    self.export_progress = Some((done, total));
                }
                Response::Exported {
                    path,
                    millis,
                    bytes,
                } => {
                    self.export_progress = None;
                    self.status = format!(
                        "Saved {} ({}, {:.1}s)",
                        path.display(),
                        format_bytes(bytes as f64),
                        millis / 1000.0
                    );
                }
                Response::ExportCancelled => {
                    self.export_progress = None;
                    self.status = "Export cancelled".into();
                }
                Response::Error(e) => {
                    self.loading = false;
                    if e.starts_with("export failed") {
                        self.export_progress = None;
                        self.status.clear();
                    }
                    self.error = Some(e);
                }
            }
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.first() {
            let path = file.path().to_path_buf();
            if path.as_os_str().is_empty() {
                match file.bytes() {
                    Ok(bytes) => self.open(Source::Bytes {
                        name: "dropped file".into(),
                        bytes,
                    }),
                    Err(e) => self.error = Some(e),
                }
            } else {
                self.open(Source::Path(path));
            }
        }

        if self.export_dialog_open {
            return; // the modal owns the keyboard
        }
        let wants_kb = ctx.egui_wants_keyboard_input();
        let (open, save, prev, next, space) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(Key::O),
                i.modifiers.command && i.key_pressed(Key::S),
                !wants_kb && i.key_pressed(Key::ArrowLeft),
                !wants_kb && i.key_pressed(Key::ArrowRight),
                !wants_kb && i.key_pressed(Key::Space),
            )
        });
        if open {
            self.open_dialog();
        }
        if save {
            self.open_export_dialog();
        }
        if space && self.video.is_some() {
            self.toggle_play();
        }
        if (prev || next) && self.image_name.is_some() {
            let idx = FilterId::ALL
                .iter()
                .position(|f| *f == self.settings.filter)
                .unwrap_or(0) as isize;
            let n = FilterId::ALL.len() as isize;
            let new = (idx + if next { 1 } else { -1 }).rem_euclid(n);
            self.settings.filter = FilterId::ALL[new as usize];
        }
    }

    fn request_preview_if_changed(&mut self) {
        if self.image_name.is_none() || self.loading {
            return;
        }
        if self.last_sent.as_ref() != Some(&self.settings) {
            self.generation += 1;
            self.last_sent = Some(self.settings.clone());
            self.send(Request::Preview {
                generation: self.generation,
                settings: self.settings.clone(),
            });
        }
    }

    // ------------------------------------------------------------------ panels

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Retrogram").strong().size(18.0));
            ui.separator();
            if ui.button("Open…").on_hover_text("Ctrl+O").clicked() {
                self.open_dialog();
            }
            let has_image = self.image_name.is_some();
            ui.add_enabled_ui(has_image && self.export_progress.is_none(), |ui| {
                if ui.button("Export…").on_hover_text("Ctrl+S").clicked() {
                    self.open_export_dialog();
                }
            });
            ui.add_enabled_ui(has_image, |ui| {
                if ui
                    .button("Reset")
                    .on_hover_text("Back to Normal with no edits")
                    .clicked()
                {
                    self.settings = Settings::default();
                }
            });
            if let Some((done, total)) = self.export_progress {
                ui.separator();
                let bar = if total > 0 {
                    let f = done as f32 / total as f32;
                    egui::ProgressBar::new(f)
                        .text(format!("{done} / {total} frames  ({:.0}%)", f * 100.0))
                } else {
                    egui::ProgressBar::new(0.0).animate(true).text("Exporting…")
                };
                ui.add(bar.desired_width(260.0));
                if self.video.is_some() && ui.button("Cancel").clicked() {
                    self.cancel_export();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if has_image && self.render_ms > 0.0 {
                    ui.weak(format!("{:.0} ms", self.render_ms));
                }
                ui.label(&self.status);
            });
        });
    }

    fn timeline(&mut self, ui: &mut Ui) {
        let Some(info) = self.video.clone() else {
            return;
        };
        ui.horizontal(|ui| {
            let icon = if self.playing { "⏸" } else { "▶" };
            if ui
                .add_sized(
                    [36.0, 24.0],
                    egui::Button::new(RichText::new(icon).size(16.0)),
                )
                .on_hover_text("Play / pause (Space)")
                .clicked()
            {
                self.toggle_play();
            }
            let label = format!(
                "{} / {}",
                format_time(self.time),
                format_time(info.duration)
            );
            ui.monospace(label);
            ui.spacing_mut().slider_width = (ui.available_width() - 12.0).max(80.0);
            let mut t = self.time;
            let resp = ui.add(
                egui::Slider::new(&mut t, 0.0..=info.duration.max(0.01))
                    .show_value(false)
                    .trailing_fill(true),
            );
            if resp.changed() {
                if self.playing {
                    self.playing = false;
                    self.send(Request::Pause);
                }
                self.time = t;
                self.send(Request::Seek { time: t });
            }
        });
    }

    fn filter_strip(&mut self, ui: &mut Ui) {
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for id in FilterId::ALL {
                        let selected = self.settings.filter == id;
                        ui.vertical(|ui| {
                            ui.set_width(118.0);
                            let name = if id.is_video_filter() {
                                format!("{} ▶", id.name())
                            } else {
                                id.name().to_string()
                            };
                            let label = RichText::new(name).size(12.0);
                            let label = if selected { label.strong() } else { label };
                            let l = ui.vertical_centered(|ui| ui.label(label)).inner;
                            if id.is_video_filter() {
                                l.on_hover_text("One of Instagram's video filters");
                            }
                            let resp = match self.thumbs.get(&id) {
                                Some(tex) => ui.add(
                                    egui::Button::image(
                                        egui::Image::new(tex).fit_to_exact_size(vec2(112.0, 112.0)),
                                    )
                                    .selected(selected),
                                ),
                                None => ui.add_sized(
                                    [118.0, 118.0],
                                    egui::Button::new("…").selected(selected),
                                ),
                            };
                            if resp.clicked() {
                                if selected {
                                    // Like the app: tapping the active filter again opens its strength slider.
                                    self.tab = Tab::Filter;
                                }
                                self.settings.filter = id;
                            }
                            if selected {
                                resp.scroll_to_me(Some(Align::Center));
                            }
                        });
                    }
                });
            });
    }

    fn side_panel(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Filter, RichText::new("FILTER").strong());
            ui.selectable_value(&mut self.tab, Tab::Edit, RichText::new("EDIT").strong());
            ui.selectable_value(&mut self.tab, Tab::Misc, RichText::new("MISC").strong());
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                Tab::Filter => self.filter_tab(ui),
                Tab::Edit => self.edit_tab(ui),
                Tab::Misc => self.misc_tab(ui),
            });
    }

    fn filter_tab(&mut self, ui: &mut Ui) {
        let is_video = self.video.is_some();
        let s = &mut self.settings;
        ui.heading(s.filter.name());
        ui.add_space(4.0);
        ui.add_enabled_ui(s.filter != FilterId::Normal, |ui| {
            tool_slider(ui, "Strength", &mut s.strength, 0.0..=100.0, 100.0);
            let has_border = s.filter.border_texture().is_some();
            ui.add_enabled(has_border, egui::Checkbox::new(&mut s.border, "Border"))
                .on_disabled_hover_text("Willow draws its own thin frame");
        });
        ui.add_space(10.0);
        if is_video {
            ui.weak(
                "Videos use the filters' VIDEO_MODE, as Instagram did: no grain, \
                 vignettes, edge burn or light leaks.",
            );
            ui.add_space(4.0);
        }
        ui.weak("← / → cycle filters. Tap the selected filter in the strip to come back here.");
    }

    fn edit_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        section(ui, "Lux");
        tool_slider(ui, "Lux", &mut s.lux, 0.0..=100.0, 0.0);

        section(ui, "Adjust");
        tool_slider(ui, "Brightness", &mut s.brightness, -100.0..=100.0, 0.0);
        tool_slider(ui, "Contrast", &mut s.contrast, -100.0..=100.0, 0.0);
        tool_slider(ui, "Structure", &mut s.structure, 0.0..=100.0, 0.0);
        tool_slider(ui, "Warmth", &mut s.warmth, -100.0..=100.0, 0.0);
        tool_slider(ui, "Saturation", &mut s.saturation, -100.0..=100.0, 0.0);
        tool_slider(ui, "Fade", &mut s.fade, 0.0..=100.0, 0.0);
        tool_slider(ui, "Highlights", &mut s.highlights, -100.0..=100.0, 0.0);
        tool_slider(ui, "Shadows", &mut s.shadows, -100.0..=100.0, 0.0);
        tool_slider(ui, "Vignette", &mut s.vignette, 0.0..=100.0, 0.0);
        tool_slider(ui, "Sharpen", &mut s.sharpen, 0.0..=100.0, 0.0);

        section(ui, "Color");
        tint_picker(
            ui,
            "Shadows",
            &mut s.tint_shadows,
            &mut s.tint_shadows_amount,
        );
        tint_picker(
            ui,
            "Highlights",
            &mut s.tint_highlights,
            &mut s.tint_highlights_amount,
        );

        section(ui, "Tilt Shift (lens blur)");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut s.tilt, TiltMode::Off, "Off");
            ui.selectable_value(&mut s.tilt, TiltMode::Radial, "Radial");
            ui.selectable_value(&mut s.tilt, TiltMode::Linear, "Linear");
        });
        if s.tilt != TiltMode::Off {
            tool_slider(ui, "Focus size", &mut s.tilt_size, 5.0..=100.0, 30.0);
            if s.tilt == TiltMode::Linear {
                tool_slider(ui, "Angle", &mut s.tilt_angle, -90.0..=90.0, 0.0);
            }
            ui.weak("Click or drag on the image to move the focus point.");
        }

        ui.add_space(12.0);
        if ui.button("Reset edits").clicked() {
            *s = s.reset_adjustments();
        }
    }

    fn misc_tab(&mut self, ui: &mut Ui) {
        let is_video = self.video.is_some();
        let cam = &mut self.settings.camera;
        section(ui, "Camera emulation");
        ui.weak(
            "Shoot it on an old iPhone: applied to the picture before the filter and edits, \
             the way the phone's camera did it before Instagram saw the shot.",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_sized([78.0, 18.0], egui::Label::new("Device"));
            egui::ComboBox::from_id_salt("camera-device")
                .selected_text(cam.device.map_or("Off", Device::name))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut cam.device, None, "Off");
                    for d in Device::ALL {
                        ui.selectable_value(&mut cam.device, Some(d), d.name());
                    }
                });
        });
        let Some(device) = cam.device else {
            return;
        };
        let spec = device.spec();
        let stab = match (spec.standard_vis, spec.cinematic_vis) {
            (_, true) => "standard + cinematic stabilization",
            (true, false) => "standard stabilization",
            _ => "no video stabilization",
        };
        ui.weak(format!(
            "{:.0} MP stills · {} video · ISO {:.0}–{:.0} · {stab}",
            spec.megapixels(),
            spec.video_label(),
            spec.iso.0,
            spec.iso.1
        ));
        ui.add_space(6.0);

        let (cw, ch) = if is_video { spec.video } else { spec.still };
        ui.checkbox(
            &mut cam.resolution,
            format!("Capture resolution ({cw}×{ch})"),
        )
        .on_hover_text("Downsample to the camera's capture size, then back up (softer detail)");

        ui.checkbox(&mut cam.noise, "Sensor noise (grain)");
        if cam.noise {
            let (lo, hi) = spec.iso;
            cam.iso = cam.iso.clamp(lo, hi);
            ui.horizontal(|ui| {
                ui.add_sized([78.0, 18.0], egui::Label::new("ISO"));
                ui.add(
                    egui::Slider::new(&mut cam.iso, lo..=hi)
                        .logarithmic(true)
                        .step_by(1.0)
                        .trailing_fill(true),
                )
                .on_hover_text("Low = daylight, high = dim indoor light (more grain)");
            });
        }

        if is_video {
            section(ui, "Video stabilization");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut cam.stabilization, VideoStabilization::Off, "Off");
                ui.add_enabled_ui(spec.standard_vis, |ui| {
                    ui.selectable_value(
                        &mut cam.stabilization,
                        VideoStabilization::Standard,
                        "Standard",
                    )
                })
                .response
                .on_disabled_hover_text("Needs an iPhone 4S or later");
                ui.add_enabled_ui(spec.cinematic_vis, |ui| {
                    ui.selectable_value(
                        &mut cam.stabilization,
                        VideoStabilization::Cinematic,
                        "Cinematic",
                    )
                })
                .response
                .on_disabled_hover_text("Needs an iPhone 6 or later");
            });
            let active = cam.active_stabilization();
            ui.weak(match active {
                VideoStabilization::Off => "Off: the raw handheld shake.",
                VideoStabilization::Standard => {
                    "Standard: low latency, smooths small shakes, crops the frame a little."
                }
                VideoStabilization::Cinematic => {
                    "Cinematic: looks ahead ~0.5 s for a gliding camera path, crops more."
                }
            });
            ui.weak("Stabilization moves the frame during playback and export; a paused frame shows the crop.");
        } else {
            section(ui, "Still image stabilization");
            match spec.still_stabilization {
                StillStabilization::None => {
                    ui.weak("Not available on this iPhone.");
                }
                kind => {
                    let label = if kind == StillStabilization::Optical {
                        "Optical + digital (less low-light noise)"
                    } else {
                        "Digital multi-frame (less low-light noise)"
                    };
                    ui.checkbox(&mut cam.still_stabilization, label);
                }
            }
        }
    }

    fn export_dialog(&mut self, ctx: &egui::Context) {
        if !self.export_dialog_open {
            return;
        }
        let video = self.video.clone();
        let (w, h) = (self.image_dims.0 as u32, self.image_dims.1 as u32);
        let o = &mut self.export_options;
        let mut go = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("export-dialog")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(if video.is_some() {
                "Export video"
            } else {
                "Export photo"
            });
            ui.add_space(8.0);

            ui.label(RichText::new("QUALITY").small().strong());
            ui.horizontal_wrapped(|ui| {
                for p in Preset::ALL {
                    if ui.selectable_label(o.preset == p, p.name()).clicked() {
                        o.apply_preset(p);
                    }
                }
            });
            ui.add_space(8.0);

            let before = o.clone();
            egui::Grid::new("export-grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| match &video {
                    Some(info) => video_options(ui, o, info),
                    None => photo_options(ui, o),
                });
            if *o != before {
                o.preset = Preset::Custom;
            }

            ui.add_space(6.0);
            ui.separator();
            match &video {
                Some(info) => {
                    let (ow, oh) = o.video_dims(w, h);
                    ui.label(format!(
                        "Output: {ow}×{oh} H.264 MP4, {:.2} fps, {}",
                        info.fps,
                        format_time(info.duration)
                    ));
                    match o.estimate_video_bytes(info.duration, info.has_audio) {
                        Some(b) => ui.label(format!("Estimated size: ~{}", format_bytes(b))),
                        None => ui.weak("Size depends on the content (constant quality)."),
                    };
                }
                None => {
                    let (ow, oh) = o.photo_dims(w, h);
                    let fmt = match o.photo_format {
                        PhotoFormat::Jpeg => format!("JPEG, quality {}", o.jpeg_quality),
                        PhotoFormat::Png => "PNG (lossless)".to_string(),
                    };
                    ui.label(format!("Output: {ow}×{oh}, {fmt}"));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(RichText::new("Export…").strong()).clicked() {
                        go = true;
                    }
                });
            });
        });
        if go || cancel || modal.should_close() {
            self.export_dialog_open = false;
        }
        if go {
            self.start_export();
        }
    }

    fn central(&mut self, ui: &mut Ui) {
        let avail = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(avail, Sense::click_and_drag());
        let painter = ui.painter_at(avail);

        if let Some(err) = &self.startup_error {
            painter.text(
                avail.center(),
                Align2::CENTER_CENTER,
                err,
                FontId::proportional(16.0),
                Color32::LIGHT_RED,
            );
            return;
        }

        let Some(orig) = &self.original_tex else {
            let stroke = Stroke::new(2.0, ui.visuals().weak_text_color());
            painter.rect_stroke(avail.shrink(24.0), 12.0, stroke, egui::StrokeKind::Inside);
            let text = if self.loading {
                "Loading…"
            } else {
                "Drag & drop a photo or video here\nor press Ctrl+O"
            };
            painter.text(
                avail.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(22.0),
                ui.visuals().text_color(),
            );
            self.drop_overlay(ui, avail);
            return;
        };

        let [tw, th] = orig.resolution();
        let scale = ((avail.width() - 24.0) / tw as f32).min((avail.height() - 24.0) / th as f32);
        let img_rect =
            Rect::from_center_size(avail.center(), vec2(tw as f32 * scale, th as f32 * scale));

        let tilt_active = self.settings.tilt != TiltMode::Off && self.tab == Tab::Edit;
        if tilt_active
            && (resp.dragged() || resp.clicked())
            && let Some(p) = resp.interact_pointer_pos()
        {
            let rel = (p - img_rect.min) / img_rect.size();
            self.settings.tilt_origin = (rel.x.clamp(0.0, 1.0), rel.y.clamp(0.0, 1.0));
        }

        // Press and hold on the image (or hold Space, for photos) to compare with the
        // original, like the app. For videos Space plays/pauses instead.
        let compare = (self.video.is_none()
            && ui.input(|i| i.key_down(Key::Space) && !ui.ctx().egui_wants_keyboard_input()))
            || (!tilt_active && resp.is_pointer_button_down_on());
        let tex = match (&self.preview_tex, compare) {
            (Some(p), false) => p,
            _ => orig,
        };
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex.id(), img_rect, uv, Color32::WHITE);
        if compare {
            painter.text(
                img_rect.left_top() + vec2(10.0, 10.0),
                Align2::LEFT_TOP,
                "Original",
                FontId::proportional(14.0),
                Color32::WHITE,
            );
        }

        if tilt_active && (resp.hovered() || resp.dragged()) {
            self.draw_tilt_overlay(&painter, img_rect);
        }
        self.drop_overlay(ui, avail);
    }

    fn draw_tilt_overlay(&self, painter: &egui::Painter, img: Rect) {
        let s = &self.settings;
        let stroke = Stroke::new(1.5, Color32::from_white_alpha(200));
        // staticTexCoord (s, t-up) -> screen
        let to_screen = |sx: f32, ty: f32| {
            Pos2::new(
                img.min.x + sx * img.width(),
                img.min.y + (1.0 - ty) * img.height(),
            )
        };
        let (ox, oy) = (s.tilt_origin.0, 1.0 - s.tilt_origin.1);
        let r = (s.tilt_size / 100.0).max(0.02);
        painter.circle_filled(to_screen(ox, oy), 4.0, Color32::WHITE);
        match s.tilt {
            TiltMode::Radial => {
                painter.add(egui::Shape::ellipse_stroke(
                    to_screen(ox, oy),
                    vec2(r * img.width(), r * img.height()),
                    stroke,
                ));
            }
            TiltMode::Linear => {
                let th = s.tilt_angle.to_radians();
                let n = (th.sin(), -th.cos());
                let d = (th.cos(), th.sin());
                for side in [-1.0, 1.0] {
                    let c = (ox + n.0 * r * side, oy + n.1 * r * side);
                    let a = to_screen(c.0 - d.0 * 3.0, c.1 - d.1 * 3.0);
                    let b = to_screen(c.0 + d.0 * 3.0, c.1 + d.1 * 3.0);
                    painter.with_clip_rect(img).line_segment([a, b], stroke);
                }
            }
            TiltMode::Off => {}
        }
    }

    fn drop_overlay(&self, ui: &Ui, rect: Rect) {
        let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, Color32::from_black_alpha(170));
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Drop to open",
                FontId::proportional(28.0),
                Color32::WHITE,
            );
        }
    }
}

impl eframe::App for RetrogramApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_worker(&ctx);
        self.handle_input(&ctx);

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        if let Some(err) = self.error.clone() {
            egui::Panel::top("error").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(Color32::LIGHT_RED, err);
                    if ui.small_button("✕").clicked() {
                        self.error = None;
                    }
                });
            });
        }
        if self.image_name.is_some() {
            egui::Panel::bottom("filters")
                .exact_size(160.0)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    self.filter_strip(ui);
                });
            if self.video.is_some() {
                egui::Panel::bottom("timeline").show(ui, |ui| {
                    ui.add_space(4.0);
                    self.timeline(ui);
                    ui.add_space(4.0);
                });
            }
            egui::Panel::right("controls")
                .resizable(true)
                .default_size(320.0)
                .min_size(260.0)
                .show(ui, |ui| self.side_panel(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.central(ui));
        self.export_dialog(&ctx);

        self.request_preview_if_changed();
    }
}

fn photo_options(ui: &mut Ui, o: &mut ExportOptions) {
    ui.label("Resolution");
    size_combo(
        ui,
        "photo-size",
        &mut o.photo_size,
        &PHOTO_SIZES,
        "long edge",
    );
    ui.end_row();

    ui.label("Format");
    ui.horizontal(|ui| {
        ui.selectable_value(&mut o.photo_format, PhotoFormat::Jpeg, "JPEG");
        ui.selectable_value(&mut o.photo_format, PhotoFormat::Png, "PNG");
    });
    ui.end_row();

    if o.photo_format == PhotoFormat::Jpeg {
        ui.label("JPEG quality");
        ui.add(egui::Slider::new(&mut o.jpeg_quality, 10..=100));
        ui.end_row();
    }
}

fn video_options(ui: &mut Ui, o: &mut ExportOptions, info: &VideoInfo) {
    ui.label("Resolution");
    size_combo(
        ui,
        "video-size",
        &mut o.video_size,
        &VIDEO_SIZES,
        "short edge",
    );
    ui.end_row();

    ui.label("Video");
    ui.horizontal(|ui| {
        if ui
            .radio(
                matches!(o.video_quality, VideoQuality::Bitrate(_)),
                "Bitrate",
            )
            .clicked()
            && !matches!(o.video_quality, VideoQuality::Bitrate(_))
        {
            o.video_quality = VideoQuality::Bitrate(3_500);
        }
        if ui
            .radio(
                matches!(o.video_quality, VideoQuality::Crf(_)),
                "Constant quality",
            )
            .on_hover_text("x264 CRF: the encoder picks the bitrate per scene")
            .clicked()
            && !matches!(o.video_quality, VideoQuality::Crf(_))
        {
            o.video_quality = VideoQuality::Crf(20);
        }
    });
    ui.end_row();

    match &mut o.video_quality {
        VideoQuality::Bitrate(kbps) => {
            ui.label("Bitrate");
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("video-bitrate")
                    .selected_text(format_bitrate(*kbps))
                    .show_ui(ui, |ui| {
                        for b in VIDEO_BITRATES {
                            ui.selectable_value(kbps, b, format_bitrate(b));
                        }
                    });
                ui.add(
                    egui::DragValue::new(kbps)
                        .range(50..=50_000)
                        .speed(10.0)
                        .suffix(" kbps"),
                )
                .on_hover_text("Any bitrate: drag or type a value");
            });
            ui.end_row();
        }
        VideoQuality::Crf(crf) => {
            ui.label("CRF");
            ui.add(egui::Slider::new(crf, 14..=35)).on_hover_text(
                "Lower is better. 18 ≈ visually lossless, 23 = x264 default, 28+ = small files",
            );
            ui.end_row();
        }
    }

    ui.label("Audio");
    if info.has_audio {
        egui::ComboBox::from_id_salt("audio-bitrate")
            .selected_text(format!("AAC {} kbps", o.audio_kbps))
            .show_ui(ui, |ui| {
                for b in AUDIO_BITRATES {
                    ui.selectable_value(&mut o.audio_kbps, b, format!("AAC {b} kbps"));
                }
            });
    } else {
        ui.weak("No audio track");
    }
    ui.end_row();
}

fn size_combo(
    ui: &mut Ui,
    id: &str,
    value: &mut Option<u32>,
    sizes: &[(Option<u32>, &str)],
    hint: &str,
) {
    let current = sizes
        .iter()
        .find(|(v, _)| v == value)
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| format!("{} px", value.unwrap_or(0)));
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (v, label) in sizes {
                ui.selectable_value(value, *v, *label);
            }
        })
        .response
        .on_hover_text(format!("Limits the {hint}; never upscales"));
}

fn set_texture(ctx: &egui::Context, slot: &mut Option<TextureHandle>, name: &str, f: &Frame) {
    let img = to_color_image(f);
    match slot {
        Some(t) if t.resolution() == [f.w, f.h] => t.set(img, TextureOptions::LINEAR),
        _ => *slot = Some(ctx.load_texture(name, img, TextureOptions::LINEAR)),
    }
}

fn format_time(secs: f64) -> String {
    let secs = secs.max(0.0);
    let m = (secs / 60.0).floor();
    format!("{}:{:04.1}", m as u64, secs - m * 60.0)
}

fn to_color_image(f: &Frame) -> ColorImage {
    let raw: Vec<u8> = f.px.iter().flatten().copied().collect();
    ColorImage::from_rgb([f.w, f.h], &raw)
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title.to_uppercase()).small().strong());
}

/// Instagram-style integer slider with a reset button.
fn tool_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    default: f32,
) {
    ui.horizontal(|ui| {
        ui.add_sized([78.0, 18.0], egui::Label::new(label));
        ui.add(
            egui::Slider::new(value, range)
                .step_by(1.0)
                .trailing_fill(true),
        );
        let changed = (*value - default).abs() > f32::EPSILON;
        if ui
            .add_enabled(changed, egui::Button::new("↺").small())
            .on_hover_text("Reset")
            .clicked()
        {
            *value = default;
        }
    });
}

fn tint_picker(ui: &mut Ui, label: &str, color: &mut Option<TintColor>, amount: &mut f32) {
    ui.horizontal_wrapped(|ui| {
        ui.add_sized([78.0, 18.0], egui::Label::new(label));
        if ui.selectable_label(color.is_none(), "None").clicked() {
            *color = None;
        }
        for c in TintColor::ALL {
            let [r, g, b] = c.rgb();
            let fill = Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
            let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
            let selected = *color == Some(c);
            ui.painter().circle_filled(rect.center(), 8.0, fill);
            if selected {
                ui.painter().circle_stroke(
                    rect.center(),
                    9.5,
                    Stroke::new(2.0, ui.visuals().strong_text_color()),
                );
            }
            if resp.on_hover_text(c.name()).clicked() {
                *color = Some(c);
            }
        }
    });
    if color.is_some() {
        tool_slider(ui, "  amount", amount, 0.0..=100.0, 50.0);
    }
}

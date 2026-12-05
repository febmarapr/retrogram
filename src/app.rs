use crate::worker::{Request, Response, Source, Worker};
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, FontId, Key, Layout, Pos2, Rect, RichText, Sense,
    Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use retrogram::assets::Assets;
use retrogram::engine::{FilterId, Frame, Settings, TiltMode, TintColor};
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;

const IMAGE_EXTS: [&str; 9] = [
    "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "gif", "jfif",
];

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Filter,
    Edit,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum ExportSize {
    Original,
    Instagram,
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

    tab: Tab,
    export_size: ExportSize,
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
            tab: Tab::Filter,
            export_size: ExportSize::Original,
            status: "Drop a photo to start".into(),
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
        self.error = None;
        self.status = "Loading…".into();
        self.send(Request::Load(src));
    }

    fn open_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &IMAGE_EXTS)
            .pick_file()
        {
            self.open(Source::Path(path));
        }
    }

    fn export_dialog(&mut self) {
        if self.image_name.is_none() {
            return;
        }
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
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JPEG", &["jpg", "jpeg"])
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{stem}_{filter}.jpg"))
            .save_file()
        else {
            return;
        };
        let max_edge = match self.export_size {
            ExportSize::Original => None,
            ExportSize::Instagram => Some(crate::worker::PREVIEW_EDGE),
        };
        self.status = format!("Exporting {}…", path.display());
        self.send(Request::Export {
            path,
            settings: self.settings.clone(),
            max_edge,
        });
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
                } => {
                    self.loading = false;
                    self.image_dims = (width, height);
                    self.status = format!("{name}  ·  {width}×{height}");
                    self.image_name = Some(name);
                    self.original_tex = Some(ctx.load_texture(
                        "original",
                        to_color_image(&original),
                        TextureOptions::LINEAR,
                    ));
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
                    let img = to_color_image(&frame);
                    match &mut self.preview_tex {
                        Some(t) => t.set(img, TextureOptions::LINEAR),
                        None => {
                            self.preview_tex =
                                Some(ctx.load_texture("preview", img, TextureOptions::LINEAR))
                        }
                    }
                }
                Response::Exported { path, millis } => {
                    self.status = format!("Saved {} ({:.1}s)", path.display(), millis / 1000.0);
                }
                Response::Error(e) => {
                    self.loading = false;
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
                        name: "dropped image".into(),
                        bytes,
                    }),
                    Err(e) => self.error = Some(e),
                }
            } else {
                self.open(Source::Path(path));
            }
        }

        let wants_kb = ctx.egui_wants_keyboard_input();
        let (open, save, prev, next) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(Key::O),
                i.modifiers.command && i.key_pressed(Key::S),
                !wants_kb && i.key_pressed(Key::ArrowLeft),
                !wants_kb && i.key_pressed(Key::ArrowRight),
            )
        });
        if open {
            self.open_dialog();
        }
        if save {
            self.export_dialog();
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
            ui.add_enabled_ui(has_image, |ui| {
                if ui.button("Export…").on_hover_text("Ctrl+S").clicked() {
                    self.export_dialog();
                }
                egui::ComboBox::from_id_salt("export-size")
                    .selected_text(match self.export_size {
                        ExportSize::Original => "Full resolution",
                        ExportSize::Instagram => "1080 px (Instagram)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.export_size,
                            ExportSize::Original,
                            "Full resolution",
                        );
                        ui.selectable_value(
                            &mut self.export_size,
                            ExportSize::Instagram,
                            "1080 px (Instagram)",
                        );
                    });
                if ui
                    .button("Reset")
                    .on_hover_text("Back to Normal with no edits")
                    .clicked()
                {
                    self.settings = Settings::default();
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if has_image && self.render_ms > 0.0 {
                    ui.weak(format!("{:.0} ms", self.render_ms));
                }
                ui.label(&self.status);
            });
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
                            let label = RichText::new(id.name()).size(12.0);
                            let label = if selected { label.strong() } else { label };
                            ui.vertical_centered(|ui| ui.label(label));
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
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                Tab::Filter => self.filter_tab(ui),
                Tab::Edit => self.edit_tab(ui),
            });
    }

    fn filter_tab(&mut self, ui: &mut Ui) {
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
            ui.weak("Click or drag on the photo to move the focus point.");
        }

        ui.add_space(12.0);
        if ui.button("Reset edits").clicked() {
            *s = s.reset_adjustments();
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
                "Drag & drop a photo here\nor press Ctrl+O"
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

        // Press and hold on the photo (or hold Space) to compare with the original, like the app.
        let compare = ui.input(|i| i.key_down(Key::Space) && !ui.ctx().egui_wants_keyboard_input())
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
            egui::Panel::right("controls")
                .resizable(true)
                .default_size(320.0)
                .min_size(260.0)
                .show(ui, |ui| self.side_panel(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.central(ui));

        self.request_preview_if_changed();
    }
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

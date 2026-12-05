#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    // Optional: open a photo passed on the command line.
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Retrogram")
            .with_inner_size([1360.0, 900.0])
            .with_min_inner_size([900.0, 600.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Retrogram",
        options,
        Box::new(move |cc| Ok(Box::new(app::RetrogramApp::new(cc, initial)))),
    )
}

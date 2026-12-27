#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod error;
mod explorer;
mod model;
mod presets;
mod profile;
mod registry;
mod ui;
mod validation;

use eframe::egui::Vec2;

fn main() -> eframe::Result<()> {
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Explorer New Menu Manager")
        .with_inner_size(Vec2::new(1180.0, 740.0))
        .with_min_inner_size(Vec2::new(920.0, 560.0));

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/app_icon.png")) {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Explorer New Menu Manager",
        options,
        Box::new(|cc| Ok(Box::new(ui::ExplorerMenuApp::new(cc)))),
    )
}

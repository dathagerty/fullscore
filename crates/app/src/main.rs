#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use eframe::egui::{IconData, ViewportBuilder};
    // On a Mac the icon comes with the app bundle, and an empty one here leaves it alone.
    let icon = match cfg!(target_os = "macos") {
        true => IconData::default(),
        false => eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png")).expect("our own icon"),
    };
    let viewport = ViewportBuilder::default()
        .with_title("Fullscore")
        .with_icon(icon)
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([360.0, 480.0]);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("fullscore", options, Box::new(|cc| Ok(Box::new(fullscore_app::App::new(cc)))))
}

#[cfg(target_arch = "wasm32")]
fn main() {}

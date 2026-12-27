#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Without it nothing says why the app couldn't start: eframe logs that, and leaves.
#[cfg(not(target_arch = "wasm32"))]
struct Trouble;

#[cfg(not(target_arch = "wasm32"))]
impl log::Log for Trouble {
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{} {}: {}", record.level(), record.target(), record.args());
        }
    }
    fn flush(&self) {}
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use eframe::egui::{IconData, ViewportBuilder};
    if log::set_logger(&Trouble).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    #[cfg(not(target_os = "ios"))]
    for file in std::env::args_os().skip(1).filter(|a| !a.as_encoded_bytes().starts_with(b"-")) {
        fullscore_app::given::give(file.as_ref());
    }
    #[cfg(target_os = "macos")]
    fullscore_app::mac::begin();
    // On Apple's systems the icon comes with the app bundle, and an empty one here leaves it alone.
    let icon = match cfg!(target_vendor = "apple") {
        true => IconData::default(),
        false => eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png")).expect("our own icon"),
    };
    let viewport = ViewportBuilder::default()
        .with_title("Fullscore")
        .with_icon(icon)
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([360.0, 480.0]);
    #[allow(unused_mut, reason = "only iOS changes it")]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "ios")]
    {
        fullscore_app::ios::begin();
        fullscore_app::ios::set(&mut options);
    }
    let start = |cc: &eframe::CreationContext<'_>| {
        #[cfg(target_os = "ios")]
        fullscore_app::ios::show(cc);
        fullscore_app::App::new(cc)
    };
    eframe::run_native("fullscore", options, Box::new(move |cc| Ok(Box::new(start(cc)))))
}

#[cfg(target_arch = "wasm32")]
fn main() {}

//! The fullscore editor.

mod app;
mod audio;
mod canvas;
mod editor;
mod files;
#[cfg(not(target_arch = "wasm32"))]
pub mod given;
#[cfg(target_os = "ios")]
pub mod ios;
mod keyboards;
mod kit;
#[cfg(target_os = "macos")]
pub mod mac;
mod paint;
mod playback;
mod players;
#[cfg(any(target_os = "ios", all(test, not(target_arch = "wasm32"))))]
mod reach;
mod shelf;
mod sing;
mod take;
mod theme;

pub use app::App;

/// Starts the app in the page's `<canvas id="score">`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    use wasm_bindgen::JsCast;
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("score"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("the page has a canvas with id \"score\"");
        shelf::prepare().await;
        eframe::WebRunner::new()
            .start(canvas, eframe::WebOptions::default(), Box::new(|cc| Ok(Box::new(App::new(cc)))))
            .await
            .expect("the browser supports WebGL");
    });
}

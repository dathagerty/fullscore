//! Opening and saving, on desktop, in the browser and on iOS.

use eframe::egui::DroppedFileHandle;
use score::{Score, from_json};
use std::sync::mpsc::Sender;

pub const EXTENSION: &str = "fullscore";

/// Reads our own format, MusicXML, MIDI or a MuseScore file, going by the content. Also returns what was left out.
pub fn read(bytes: &[u8]) -> Result<(Score, Vec<String>), String> {
    if bytes.trim_ascii_start().starts_with(b"{") {
        let text = String::from_utf8_lossy(bytes);
        return from_json(&text).map(|s| (s, Vec::new())).map_err(|e| e.to_string());
    }
    let import = interchange::read(bytes);
    import.map(|i| (i.score, i.lost)).map_err(|e| e.to_string())
}

pub fn is_soundfont(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"sfbk")
}

/// What came back from a file dialog, possibly much later.
pub enum Reply {
    Opened { name: String, bytes: Vec<u8> },
    /// A score that is on the shelf already, by its id there.
    #[cfg(not(target_arch = "wasm32"))]
    Kept(String),
    /// Something to tell the user.
    Notice(String),
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
mod platform {
    use super::*;

    /// Reads a file dropped on the window.
    pub fn dropped(f: DroppedFileHandle, tx: Sender<Reply>, _: eframe::egui::Context) {
        let _ = tx.send(reply(&f, f.bytes()));
    }

    pub fn open(tx: Sender<Reply>, ctx: eframe::egui::Context) {
        pick("Scores", &[EXTENSION, "musicxml", "mxl", "xml", "json", "zip", "mid", "midi", "mscz", "mscx"], tx, ctx);
    }

    pub fn open_sounds(tx: Sender<Reply>, ctx: eframe::egui::Context) {
        pick("SoundFonts", &["sf2", "sf3"], tx, ctx);
    }

    fn pick(what: &'static str, extensions: &'static [&str], tx: Sender<Reply>, ctx: eframe::egui::Context) {
        // On its own thread, so that the window keeps painting behind the dialog.
        std::thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new().add_filter(what, extensions).pick_file() else { return };
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let _ = tx.send(match std::fs::read(&path) {
                Ok(bytes) => Reply::Opened { name, bytes },
                Err(e) => Reply::Notice(format!("Couldn't open {name}: {e}.")),
            });
            ctx.request_repaint();
        });
    }

    pub fn save(tx: Sender<Reply>, ctx: eframe::egui::Context, name: String, bytes: Vec<u8>) {
        std::thread::spawn(move || {
            let Some(path) = rfd::FileDialog::new().set_file_name(&name).save_file() else { return };
            // Write beside the target, then swap, so a failure never leaves half a file.
            let part = path.with_added_extension("part");
            let done = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, &path));
            let _ = tx.send(Reply::Notice(match done {
                Ok(()) => format!("Saved {}.", path.display()),
                Err(e) => format!("Couldn't save: {e}."),
            }));
            ctx.request_repaint();
        });
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use super::*;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        /// Provided by the page: offers bytes to the user as a file. Resolves to a message.
        #[wasm_bindgen(js_name = fullscoreSave, catch)]
        async fn offer(name: &str, bytes: &[u8]) -> Result<JsValue, JsValue>;
    }

    /// Reads a file dropped on the page.
    pub fn dropped(f: DroppedFileHandle, tx: Sender<Reply>, ctx: eframe::egui::Context) {
        wasm_bindgen_futures::spawn_local(async move {
            let bytes = f.bytes_async().await;
            let _ = tx.send(reply(&f, bytes));
            ctx.request_repaint();
        });
    }

    pub fn open(tx: Sender<Reply>, ctx: eframe::egui::Context) {
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(f) = rfd::AsyncFileDialog::new().pick_file().await {
                let _ = tx.send(Reply::Opened { name: f.file_name(), bytes: f.read().await });
                ctx.request_repaint();
            }
        });
    }

    /// Browsers on phones hide files of kinds they don't know, so any may be picked.
    pub fn open_sounds(tx: Sender<Reply>, ctx: eframe::egui::Context) {
        open(tx, ctx);
    }

    pub fn save(tx: Sender<Reply>, ctx: eframe::egui::Context, name: String, bytes: Vec<u8>) {
        wasm_bindgen_futures::spawn_local(async move {
            let message = match offer(&name, &bytes).await {
                Ok(m) => m.as_string(),
                Err(e) => Some(format!("Couldn't save: {}.", e.as_string().unwrap_or("the browser refused".into()))),
            };
            if let Some(m) = message {
                let _ = tx.send(Reply::Notice(m));
                ctx.request_repaint();
            }
        });
    }
}

#[cfg(target_os = "ios")]
mod platform {
    use super::*;
    pub use crate::ios::files::{open, open as open_sounds, save};

    pub fn dropped(f: DroppedFileHandle, tx: Sender<Reply>, _: eframe::egui::Context) {
        let _ = tx.send(reply(&f, f.bytes()));
    }
}

pub use platform::{dropped, open, open_sounds, save};

fn reply(f: &DroppedFileHandle, bytes: Result<Vec<u8>, String>) -> Reply {
    let name = f.path().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match bytes {
        Ok(bytes) => Reply::Opened { name, bytes },
        Err(e) => Reply::Notice(format!("Couldn't open {name}: {e}.")),
    }
}

/// A file name from a score title.
pub fn file_name(title: &str, extension: &str) -> String {
    let plain = title.replace('♭', "b").replace('♯', " sharp");
    let safe: String =
        plain.chars().map(|c| if c.is_alphanumeric() || " -_,.".contains(c) { c } else { '-' }).collect();
    let safe = safe.trim().trim_matches('.');
    format!("{}.{extension}", if safe.is_empty() { "Untitled" } else { safe })
}

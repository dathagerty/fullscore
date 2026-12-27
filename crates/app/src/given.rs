//! Files the system gives us to open: someone tapped or double-clicked one, or named it on the
//! command line. They may come before there is an app to open them, so they wait here.

use crate::files::Reply;
use crate::shelf;
use eframe::egui::Context;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

static WAITING: Mutex<(Vec<Reply>, Option<Context>)> = Mutex::new((Vec::new(), None));

/// Reads a file at once, as it may be ours to read only now.
pub fn give(path: &Path) {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    let what = match (shelf::id_of(path), std::fs::read(path)) {
        (Some(id), _) => Reply::Kept(id),
        (None, Ok(bytes)) => Reply::Opened { name, bytes },
        (None, Err(e)) => Reply::Notice(format!("Couldn't open {name}: {e}.")),
    };
    let mut waiting = WAITING.lock().unwrap_or_else(PoisonError::into_inner);
    waiting.0.push(what);
    if let Some(ctx) = &waiting.1 {
        ctx.request_repaint();
    }
}

/// What has come since this was last asked. The context is woken when more does.
pub(crate) fn take(ctx: &Context) -> Vec<Reply> {
    let mut waiting = WAITING.lock().unwrap_or_else(PoisonError::into_inner);
    if waiting.1.is_none() {
        waiting.1 = Some(ctx.clone());
    }
    std::mem::take(&mut waiting.0)
}

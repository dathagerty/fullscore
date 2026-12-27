//! MIDI keyboards: finding them as they come and go, and what is pressed on them.

#[cfg(target_arch = "wasm32")]
#[path = "browser.rs"]
mod platform;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod platform;

use eframe::egui::Context;
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Event {
    /// A keyboard that has come, by name.
    Connected(String),
    /// One has gone, and its keys with it.
    Gone,
    Down(u8),
    Up(u8),
    AllUp,
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code))]
    Trouble(String),
}

/// What a MIDI message says about keys. Everything else is ignored.
fn key(message: &[u8]) -> Option<Event> {
    match *message {
        [status, key, velocity] if key < 128 => match (status & 0xF0, velocity) {
            (0x90, 1..) => Some(Event::Down(key)),
            (0x90, 0) | (0x80, _) => Some(Event::Up(key)),
            (0xB0, _) if matches!(key, 120 | 123) => Some(Event::AllUp),
            _ => None,
        },
        _ => None,
    }
}

/// The time in seconds, by the clock that says when keys are pressed.
pub fn now() -> f64 {
    platform::now()
}

pub struct Keyboards {
    /// Listening, while they are in use.
    open: Option<platform::Open>,
    tx: Sender<(f64, Event)>,
    rx: Receiver<(f64, Event)>,
}

impl Keyboards {
    /// Whether to use them without having been told to. A browser would ask for permission first.
    pub const USUALLY: bool = cfg!(not(target_arch = "wasm32"));

    pub fn new() -> Keyboards {
        let (tx, rx) = channel();
        Keyboards { open: None, tx, rx }
    }

    /// Whether this device or browser can have keyboards at all.
    pub fn possible() -> bool {
        platform::possible()
    }

    pub fn used(&self) -> bool {
        self.open.is_some()
    }

    pub fn use_them(&mut self, on: bool, ctx: &Context) {
        if on != self.used() {
            // Another channel, so that nothing still under way arrives after they are turned off.
            (self.tx, self.rx) = channel();
            self.open = on.then(|| platform::Open::new(self.tx.clone(), ctx.clone()));
        }
    }

    /// What has happened since last asked, and when.
    pub fn events(&mut self) -> Vec<(f64, Event)> {
        self.rx.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_keys_are_read_from_messages() {
        let say = |m: &[u8]| match key(m) {
            Some(Event::Down(k)) => format!("down {k}"),
            Some(Event::Up(k)) => format!("up {k}"),
            Some(Event::AllUp) => "all up".into(),
            _ => "-".into(),
        };
        assert_eq!(say(&[0x90, 60, 100]), "down 60");
        assert_eq!(say(&[0x95, 61, 1]), "down 61");
        assert_eq!(say(&[0x90, 60, 0]), "up 60");
        assert_eq!(say(&[0x83, 60, 64]), "up 60");
        assert_eq!(say(&[0xB0, 123, 0]), "all up");
        for m in [&[0xB0, 64, 127][..], &[0xE0, 0, 64], &[0xF8], &[0xC0, 5], &[], &[0x90, 60], &[0x90, 200, 1]] {
            assert_eq!(say(m), "-", "{m:?}");
        }
    }
}

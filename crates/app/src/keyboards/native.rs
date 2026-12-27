//! Keyboards through the system's own MIDI. Nothing says portably when one is plugged in, so a
//! thread looks now and then.

use super::{Event, key};
use eframe::egui::Context;
use midir::{Ignore, MidiInput, MidiInputConnection};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const NAME: &str = "Fullscore";
const LOOK_AGAIN: Duration = Duration::from_millis(1500);

pub fn now() -> f64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs_f64()
}

pub fn possible() -> bool {
    true
}

pub struct Open {
    /// The thread ends when this is dropped, and lets go of the keyboards.
    _stop: Sender<()>,
    /// Apple's systems tell a program of new keyboards on the thread that first asked for them, and
    /// only if that has an event loop, as this one does.
    _first: Option<MidiInput>,
}

impl Open {
    pub fn new(tx: Sender<(f64, Event)>, ctx: Context) -> Open {
        let first = MidiInput::new(NAME).ok();
        let (stop, stopped) = channel();
        // Without MIDI on this computer there is nothing to wait for.
        if first.is_some() {
            std::thread::spawn(move || {
                let mut found = Vec::new();
                loop {
                    look(&mut found, &tx, &ctx);
                    if !matches!(stopped.recv_timeout(LOOK_AGAIN), Err(RecvTimeoutError::Timeout)) {
                        return;
                    }
                }
            });
        }
        Open { _stop: stop, _first: first }
    }
}

/// Lets go of keyboards that have gone, and listens to those that have come.
fn look(found: &mut Vec<(String, MidiInputConnection<()>)>, tx: &Sender<(f64, Event)>, ctx: &Context) {
    let Ok(input) = MidiInput::new(NAME) else { return };
    let ports = input.ports();
    let tell = |e: Event| {
        let _ = tx.send((now(), e));
        ctx.request_repaint();
    };
    let before = found.len();
    found.retain(|(id, _)| ports.iter().any(|p| p.id() == *id));
    if found.len() < before {
        tell(Event::Gone);
    }
    for port in ports {
        let id = port.id();
        let Ok(name) = input.port_name(&port) else { continue };
        // Linux has a port that only repeats what programs send to it.
        if found.iter().any(|f| f.0 == id) || name.contains("Midi Through") {
            continue;
        }
        let Ok(mut own) = MidiInput::new(NAME) else { continue };
        own.ignore(Ignore::All);
        let (tx, ctx) = (tx.clone(), ctx.clone());
        let hear = move |_, message: &[u8], _: &mut ()| {
            if let Some(e) = key(message) {
                let _ = tx.send((now(), e));
                ctx.request_repaint();
            }
        };
        // One that another program holds may be free later.
        if let Ok(c) = own.connect(&port, "keys", hear, ()) {
            found.push((id, c));
            tell(Event::Connected(name));
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{Event, Keyboards};
    use midir::MidiOutput;
    use midir::os::unix::VirtualOutput;
    use std::time::{Duration, Instant};

    #[test]
    fn a_keyboard_is_heard_when_it_comes_and_missed_when_it_goes() {
        // Computers without MIDI, such as most that run tests, have nothing to try this on.
        let Ok(out) = MidiOutput::new("Test") else { return };
        let Ok(mut keyboard) = out.create_virtual("Test keyboard") else { return };
        let mut k = Keyboards::new();
        k.use_them(true, &eframe::egui::Context::default());
        let mut wait = |wanted: &dyn Fn(&Event) -> bool| {
            let end = Instant::now() + Duration::from_secs(10);
            while Instant::now() < end {
                if k.events().iter().any(|e| wanted(&e.1)) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        assert!(wait(&|e| matches!(e, Event::Connected(name) if name.contains("Test keyboard"))));
        keyboard.send(&[0x90, 60, 90]).unwrap();
        assert!(wait(&|e| matches!(e, Event::Down(60))));
        drop(keyboard);
        assert!(wait(&|e| matches!(e, Event::Gone)));
    }
}

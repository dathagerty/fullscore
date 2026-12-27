//! Keyboards through Web MIDI, which Safari lacks and other browsers ask permission for.

use super::{Event, key};
use eframe::egui::Context;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{MidiAccess, MidiConnectionEvent, MidiInput, MidiMessageEvent, MidiPortDeviceState, MidiPortType};

pub fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map_or(0.0, |p| p.now() / 1000.0)
}

pub fn possible() -> bool {
    web_sys::window().is_some_and(|w| js_sys::Reflect::has(&w.navigator(), &"requestMIDIAccess".into()).unwrap_or(false))
}

pub struct Open(Rc<RefCell<Desk>>);

#[derive(Default)]
struct Desk {
    closed: bool,
    access: Option<MidiAccess>,
    changed: Option<Closure<dyn FnMut(MidiConnectionEvent)>>,
    pressed: Option<Closure<dyn FnMut(MidiMessageEvent)>>,
}

impl Open {
    pub fn new(tx: Sender<(f64, Event)>, ctx: Context) -> Open {
        let desk = Rc::new(RefCell::new(Desk::default()));
        let tell_at = move |when: f64, e: Event| {
            let _ = tx.send((when, e));
            ctx.request_repaint();
        };
        let say = tell_at.clone();
        let tell = move |e: Event| tell_at(now(), e);
        let open = Open(desk.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let Some(access) = ask().await else {
                return tell(Event::Trouble("The browser doesn’t let this page use MIDI keyboards. Its settings for this site may allow it.".into()));
            };
            let mut d = desk.borrow_mut();
            if d.closed {
                return;
            }
            let pressed = Closure::new(move |m: MidiMessageEvent| {
                if let Some(e) = m.data().ok().and_then(|bytes| key(&bytes)) {
                    // This may come late, after a long frame.
                    say(m.time_stamp() / 1000.0, e);
                }
            });
            let hear = pressed.as_ref().unchecked_ref::<js_sys::Function>().clone();
            let listen = {
                let (tell, hear) = (tell.clone(), hear.clone());
                move |input: &MidiInput| {
                    input.set_onmidimessage(Some(&hear));
                    tell(Event::Connected(input.name().unwrap_or_else(|| "A MIDI keyboard".into())));
                }
            };
            let inputs: js_sys::Map = access.inputs().unchecked_into();
            inputs.for_each(&mut |input, _| listen(input.unchecked_ref()));
            let changed = Closure::new(move |e: MidiConnectionEvent| {
                let Some(port) = e.port().filter(|p| p.type_() == MidiPortType::Input) else { return };
                let input: &MidiInput = port.unchecked_ref();
                match port.state() {
                    MidiPortDeviceState::Disconnected => {
                        input.set_onmidimessage(None);
                        tell(Event::Gone);
                    }
                    // Listening opens the port, which is reported here as well.
                    _ if input.onmidimessage().is_none() => listen(input),
                    _ => {}
                }
            });
            access.set_onstatechange(Some(changed.as_ref().unchecked_ref()));
            (d.access, d.changed, d.pressed) = (Some(access), Some(changed), Some(pressed));
        });
        open
    }
}

async fn ask() -> Option<MidiAccess> {
    let access = web_sys::window()?.navigator().request_midi_access().ok()?;
    JsFuture::from(access).await.ok()?.dyn_into().ok()
}

impl Drop for Open {
    fn drop(&mut self) {
        let mut d = self.0.borrow_mut();
        d.closed = true;
        if let Some(access) = d.access.take() {
            access.set_onstatechange(None);
            let inputs: js_sys::Map = access.inputs().unchecked_into();
            inputs.for_each(&mut |input, _| input.unchecked_ref::<MidiInput>().set_onmidimessage(None));
        }
    }
}

//! Sound through Web Audio. There is no thread to work in, so sounds are unpacked and music is
//! rendered a little at a time: on every frame, and whenever a piece has finished sounding, which
//! keeps playing going while the page is hidden.

use super::{LEAD, OVERLAP, Start, Status};
use eframe::egui::Context;
use perform::Performance;
use sound::{Bank, Need, Player};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AddEventListenerOptions, AudioBufferSourceNode, AudioContext, AudioContextState, GainNode};

/// Seconds rendered ahead of what is heard: enough to ride out a slow frame.
const AHEAD: f64 = 0.4;
/// Seconds of a key pressed that are heard at most.
const PRESSED: f32 = 2.5;
/// Frames in each piece handed to the browser.
const PIECE: usize = 4096;
/// Seconds the browser's sound is kept running after stopping, as the next note written needs it at once.
const KEEP: f64 = 10.0;

pub fn read_sounds(tx: Sender<Result<Bank, String>>, ctx: Context) {
    wasm_bindgen_futures::spawn_local(async move {
        let read = fetch("./orchestra.sf3").await.map_err(|()| "Couldn't fetch the sounds. Check the connection and try again.".to_string());
        let _ = tx.send(read.and_then(|b| Bank::new(b).map_err(|e| e.to_string())));
        ctx.request_repaint();
    });
}

async fn fetch(path: &str) -> Result<Vec<u8>, ()> {
    let window = web_sys::window().ok_or(())?;
    let r: web_sys::Response = JsFuture::from(window.fetch_with_str(path)).await.map_err(drop)?.dyn_into().map_err(drop)?;
    if !r.ok() {
        return Err(());
    }
    let body = JsFuture::from(r.array_buffer().map_err(drop)?).await.map_err(drop)?;
    Ok(js_sys::Uint8Array::new(&body).to_vec())
}

fn seconds() -> f64 {
    js_sys::Date::now() / 1000.0
}

pub struct Output(Rc<RefCell<Desk>>);

#[derive(Default)]
struct Desk {
    audio: Option<AudioContext>,
    playing: Option<Playing>,
    speed: f64,
    /// Called when a piece ends.
    next: Option<Closure<dyn FnMut()>>,
    idle: Option<f64>,
    /// Keys being held, and how loud they are.
    held: Vec<(u8, GainNode)>,
}

struct Playing {
    bank: Arc<Bank>,
    player: Player,
    needs: VecDeque<Need>,
    from: f64,
    count_in: bool,
    begun: bool,
    volume: GainNode,
    /// When everything handed over so far will have been heard, by the browser's sound clock.
    until: f64,
    /// When pieces start, their place in the performance, and speed.
    marks: VecDeque<(f64, f64, f64)>,
}

impl Output {
    pub fn new() -> Output {
        let desk = Rc::new(RefCell::new(Desk { speed: 1.0, ..Default::default() }));
        let weak = Rc::downgrade(&desk);
        desk.borrow_mut().next = Some(Closure::new(move || {
            if let Some(d) = weak.upgrade()
                && let Ok(mut d) = d.try_borrow_mut()
            {
                d.work(4.0);
            }
        }));
        // Browsers let sound begin only while handling a touch or key, which is long over when a
        // frame is drawn. So it is opened with the first touch, and rests until wanted.
        let weak = Rc::downgrade(&desk);
        let unlock = Closure::<dyn FnMut()>::new(move || {
            if let Some(d) = weak.upgrade()
                && let Ok(mut d) = d.try_borrow_mut()
            {
                d.unlock();
            }
        });
        if let Some(w) = web_sys::window() {
            let options = AddEventListenerOptions::new();
            options.set_capture(true);
            options.set_passive(true);
            for event in ["pointerup", "touchend", "keydown"] {
                let _ = w.add_event_listener_with_callback_and_add_event_listener_options(event, unlock.as_ref().unchecked_ref(), &options);
            }
        }
        unlock.forget();
        Output(desk)
    }

    pub fn start(&mut self, s: Start) -> Result<(), String> {
        let mut d = self.0.borrow_mut();
        d.unlock();
        let audio = d.audio.clone().ok_or("This browser can't play sound.")?;
        d.idle = None;
        session("playback");
        let _ = audio.resume();
        let volume = audio.create_gain().map_err(|_| "This browser can't play sound.")?;
        let _ = volume.connect_with_audio_node(&audio.destination());
        let mut player = Player::new(s.bank.clone(), s.what, audio.sample_rate());
        player.set_levels(|t| s.levels[t]);
        player.set_speed(s.speed);
        player.set_metronome(s.metronome);
        player.set_passage(s.passage);
        d.speed = s.speed;
        d.fade(f64::from(OVERLAP));
        let needs = player.needs(s.passage.map_or(s.from, |p| p.0.min(s.from))).into();
        d.playing = Some(Playing { bank: s.bank, player, needs, from: s.from, count_in: s.count_in, begun: false, volume, until: 0.0, marks: VecDeque::new() });
        Ok(())
    }

    pub fn stop(&mut self) {
        let mut d = self.0.borrow_mut();
        if d.playing.is_some() {
            d.fade(0.03);
            d.let_go(None);
            d.idle = Some(seconds());
        }
    }

    /// Lets a note be heard over what is playing.
    pub fn press(&mut self, key: u8, bank: &Arc<Bank>, what: Arc<Performance>) {
        let mut d = self.0.borrow_mut();
        d.let_go(Some(key));
        let Some(audio) = d.audio.clone() else { return };
        let mut player = Player::new(bank.clone(), what, audio.sample_rate());
        player.needs(0.0).iter().for_each(|n| bank.unpack(n.sample));
        player.seek(0.0);
        // All of it at once, so that it can start at once.
        let mut frames = vec![[0.0f32; 2]; (audio.sample_rate() * PRESSED) as usize];
        player.render(&mut frames);
        let begin = || {
            let volume = audio.create_gain().ok()?;
            volume.connect_with_audio_node(&audio.destination()).ok()?;
            piece(&audio, &frames, &volume)?.start().ok()?;
            Some(volume)
        };
        d.held.extend(begin().map(|volume| (key, volume)));
    }
    pub fn let_go(&mut self, key: u8) {
        self.0.borrow_mut().let_go(Some(key));
    }

    pub fn set_speed(&mut self, speed: f64) {
        let mut d = self.0.borrow_mut();
        d.speed = speed;
        if let Some(p) = &mut d.playing {
            p.player.set_speed(speed);
        }
    }

    pub fn set_levels(&mut self, levels: &[f32]) {
        let mut d = self.0.borrow_mut();
        if let Some(p) = &mut d.playing {
            p.player.set_levels(|t| levels[t]);
            // Others may be needed sooner now.
            p.needs = p.player.needs(if p.begun { p.player.now() } else { p.from }).into();
        }
    }

    pub fn set_metronome(&mut self, on: bool) {
        if let Some(p) = &mut self.0.borrow_mut().playing {
            p.player.set_metronome(on);
        }
    }

    pub fn set_passage(&mut self, passage: Option<(f64, f64)>) {
        if let Some(p) = &mut self.0.borrow_mut().playing {
            p.player.set_passage(passage);
            let from = if p.begun { p.player.now() } else { p.from };
            p.needs = p.player.needs(passage.map_or(from, |p| p.0.min(from))).into();
        }
    }

    pub fn status(&mut self) -> Status {
        let mut d = self.0.borrow_mut();
        d.work(4.0);
        let Desk { audio: Some(audio), playing: Some(p), .. } = &mut *d else { return Status::Preparing };
        let number = |name: &str| js_sys::Reflect::get(audio, &name.into()).ok().and_then(|v| v.as_f64()).filter(|v| v.is_finite());
        let late = number("outputLatency").filter(|v| *v > 0.0).or_else(|| number("baseLatency")).unwrap_or(0.0);
        let t = audio.current_time() - late;
        if p.begun && p.player.is_finished() && t > p.until {
            return Status::Finished;
        }
        while p.marks.get(1).is_some_and(|m| m.0 <= t) {
            p.marks.pop_front();
        }
        match p.marks.front() {
            Some((when, at, speed)) => Status::At(at + (t - when).max(0.0) * speed),
            None => Status::Preparing,
        }
    }

    /// Suspends the browser's sound when it has not been needed for a while.
    pub fn rest(&mut self, ctx: &Context) {
        let mut d = self.0.borrow_mut();
        let Some(since) = d.idle else { return };
        if seconds() - since >= KEEP {
            d.idle = None;
            session("auto");
            if let Some(a) = &d.audio {
                let _ = a.suspend();
            }
        } else {
            ctx.request_repaint_after_secs(KEEP as f32);
        }
    }
}

/// Tells an iPhone or iPad whether this is music, to be heard even with the ring switch off.
fn session(kind: &str) {
    let Some(w) = web_sys::window() else { return };
    let get = |o: &JsValue, k: &str| js_sys::Reflect::get(o, &k.into()).ok().filter(|v| v.is_object());
    if let Some(s) = get(&w, "navigator").and_then(|n| get(&n, "audioSession")) {
        let _ = js_sys::Reflect::set(&s, &"type".into(), &kind.into());
    }
}

impl Desk {
    /// Lets one key fall silent, or all.
    fn let_go(&mut self, key: Option<u8>) {
        let Some(a) = &self.audio else { return };
        for (_, volume) in self.held.extract_if(.., |h| key.is_none_or(|k| k == h.0)) {
            let (gain, t) = (volume.gain(), a.current_time());
            let _ = gain.set_value_at_time(1.0, t);
            let _ = gain.linear_ramp_to_value_at_time(0.0, t + 0.15);
        }
    }

    /// Lets the pieces already handed over go quiet, without a click.
    fn fade(&mut self, over: f64) {
        let Some(p) = self.playing.take() else { return };
        if let Some(a) = &self.audio {
            let (gain, t) = (p.volume.gain(), a.current_time());
            let _ = gain.set_value_at_time(1.0, t);
            let _ = gain.linear_ramp_to_value_at_time(0.0, t + over);
        }
    }

    fn unlock(&mut self) {
        match &self.audio {
            None => {
                let Ok(a) = AudioContext::new() else { return };
                let _ = a.resume();
                self.audio = Some(a);
                self.idle = Some(seconds());
            }
            // A phone call or another app may have taken the sound away.
            Some(a) if self.playing.is_some() && a.state() != AudioContextState::Running => {
                let _ = a.resume();
            }
            _ => {}
        }
    }

    /// Unpacks sounds for about this many milliseconds, or as long as it takes for those needed
    /// at once, and renders what is due.
    fn work(&mut self, spare: f64) {
        let Desk { audio: Some(audio), playing: Some(p), next: Some(next), .. } = self else { return };
        let began = js_sys::Date::now();
        let spent = || js_sys::Date::now() - began;
        if !p.begun {
            while p.needs.front().is_some_and(|n| n.at <= p.from + LEAD) {
                if spent() > 25.0 {
                    return;
                }
                p.unpack();
            }
            if p.count_in { p.player.count_in(p.from) } else { p.player.seek(p.from) }
            p.begun = true;
            p.until = audio.current_time() + 0.05;
        }
        let soon = p.player.now() + self.speed;
        while p.needs.front().is_some_and(|n| n.at <= soon) {
            p.unpack();
        }
        while p.until - audio.current_time() < AHEAD && !p.player.is_finished() {
            // After falling behind, go on from now.
            p.until = p.until.max(audio.current_time() + 0.01);
            let (at, counting) = (p.player.now(), p.player.is_counting());
            let Some(length) = p.hand_over(audio, next) else { return };
            // While counting, it stands still, and may start within a piece.
            let moved = (p.player.now() - at) / self.speed;
            let still = if counting { length - moved } else { 0.0 };
            if still > 0.0 {
                p.marks.push_back((p.until, at, 0.0));
            }
            if moved != 0.0 {
                p.marks.push_back((p.until + still, at, self.speed));
            }
            p.until += length;
        }
        while spent() < spare && !p.needs.is_empty() {
            p.unpack();
        }
    }
}

impl Playing {
    fn unpack(&mut self) {
        if let Some(n) = self.needs.pop_front() {
            self.bank.unpack(n.sample);
        }
    }

    /// Renders one piece and schedules it. Returns its length in seconds.
    fn hand_over(&mut self, audio: &AudioContext, next: &Closure<dyn FnMut()>) -> Option<f64> {
        let mut frames = [[0.0f32; 2]; PIECE];
        self.player.render(&mut frames);
        let source = piece(audio, &frames, &self.volume)?;
        source.add_event_listener_with_callback("ended", next.as_ref().unchecked_ref()).ok()?;
        source.start_with_when(self.until).ok()?;
        Some(PIECE as f64 / f64::from(audio.sample_rate()))
    }
}

/// Gets some sound ready to start.
fn piece(audio: &AudioContext, frames: &[[f32; 2]], volume: &GainNode) -> Option<AudioBufferSourceNode> {
    let buffer = audio.create_buffer(2, frames.len() as u32, audio.sample_rate()).ok()?;
    for side in 0..2 {
        let one: Vec<f32> = frames.iter().map(|f| f[side]).collect();
        buffer.copy_to_channel(&one, side as i32).ok()?;
    }
    let source = audio.create_buffer_source().ok()?;
    source.set_buffer(Some(&buffer));
    source.connect_with_audio_node(volume).ok()?;
    Some(source)
}

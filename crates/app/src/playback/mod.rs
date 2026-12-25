//! Playing the score: from where, how fast, and where it has got to. Reaching the loudspeakers
//! differs between desktop and browser, and is left to `Output`.

#[cfg(not(target_arch = "wasm32"))]
#[path = "desktop.rs"]
mod output;
#[cfg(target_arch = "wasm32")]
#[path = "browser.rs"]
mod output;

use crate::editor::{Editor, Selection};
use eframe::egui::Context;
use output::Output;
use perform::Performance;
use score::{Frac, Loc};
use sound::Bank;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Seconds of music whose sounds must be ready before starting.
const LEAD: f64 = 2.0;

/// What an `Output` is doing.
enum Status {
    Preparing,
    /// Seconds into the performance, as heard.
    At(f64),
    Finished,
    #[cfg(not(target_arch = "wasm32"))]
    Failed(String),
}

/// What an `Output` needs to begin.
struct Start {
    bank: Arc<Bank>,
    what: Arc<Performance>,
    from: f64,
    speed: f64,
    heard: Vec<bool>,
}

/// A moment in the score, as a measure and whole notes into it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Playhead {
    pub measure: usize,
    pub at: f64,
    pub moving: bool,
}

pub struct Playback {
    out: Output,
    sounds: Sounds,
    /// Name of the SoundFont used instead of ours.
    pub borrowed: Option<String>,
    speed: f32,
    pub only_shown: bool,
    now: Option<Now>,
    tx: Sender<Result<Bank, String>>,
    rx: Receiver<Result<Bank, String>>,
}

enum Sounds {
    Unread,
    Coming,
    Ready(Arc<Bank>),
}

struct Now {
    what: Arc<Performance>,
    version: u64,
    /// What was selected, to notice when playing should go elsewhere.
    selection: Selection,
    cursor: Loc,
    at: f64,
    state: State,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// Waiting for the sounds to be read.
    Wanted,
    Preparing,
    Playing,
    Paused,
}

/// Where playing starts, going by what is selected or being written.
fn start_of(ed: &Editor) -> Option<(usize, Frac)> {
    if ed.writing {
        // What was just written lies before the cursor.
        let c = ed.cursor;
        return Some((if c.at == Frac::ZERO { c.measure.saturating_sub(1) } else { c.measure }, Frac::ZERO));
    }
    match ed.selection {
        Selection::Note(e) => Some((e.loc.measure, e.loc.at)),
        Selection::Span { from, to } => Some((from.measure, from.at).min((to.measure, to.at))),
        Selection::Measures { .. } => ed.block().map(|b| (b.1.start, Frac::ZERO)),
        Selection::Direction(id) => {
            let d = ed.score().staff_measure(id.staff, id.measure).directions.get(id.index)?;
            Some((id.measure, d.at))
        }
        Selection::None => None,
    }
}

impl Playback {
    pub fn new() -> Playback {
        let (tx, rx) = channel();
        Playback {
            out: Output::new(),
            sounds: Sounds::Unread,
            borrowed: None,
            speed: 1.0,
            only_shown: false,
            now: None,
            tx,
            rx,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.now.as_ref().is_some_and(|n| n.state != State::Paused)
    }

    /// Whether sounds are still being got ready.
    pub fn is_waiting(&self) -> bool {
        self.now.as_ref().is_some_and(|n| matches!(n.state, State::Wanted | State::Preparing))
    }

    pub fn playhead(&self) -> Option<Playhead> {
        let n = self.now.as_ref()?;
        let (measure, at) = n.what.clock.place(n.at);
        Some(Playhead { measure, at, moving: n.state == State::Playing })
    }

    /// Pauses, or plays: from where it was paused, unless something else has been selected since.
    pub fn toggle(&mut self, ed: &Editor) {
        if self.is_playing() {
            self.out.stop();
            if let Some(n) = &mut self.now {
                n.state = State::Paused;
            }
            return;
        }
        let same = |n: &&Now| n.version == ed.doc.version() && n.selection == ed.selection && n.cursor == ed.cursor;
        let paused = self.now.as_ref().filter(same).map(|n| n.at);
        self.play(ed, paused);
    }

    pub fn restart(&mut self, ed: &Editor) {
        self.play(ed, Some(0.0));
    }

    fn play(&mut self, ed: &Editor, from: Option<f64>) {
        let what = Arc::new(Performance::new(ed.score()));
        let at = from.or_else(|| start_of(ed).map(|(m, at)| what.clock.seconds_at(m, at))).unwrap_or(0.0);
        self.now = Some(Now {
            what,
            version: ed.doc.version(),
            selection: ed.selection,
            cursor: ed.cursor,
            at,
            state: State::Wanted,
        });
    }

    pub fn stop(&mut self) {
        self.out.stop();
        self.now = None;
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.out.set_speed(f64::from(speed));
    }

    /// Plays with the sounds of a SoundFont file from now on, or with ours again.
    pub fn use_sounds(&mut self, file: Option<(String, Vec<u8>)>) -> Result<(), String> {
        self.stop();
        self.sounds = Sounds::Unread;
        self.borrowed = None;
        if let Some((name, bytes)) = file {
            self.sounds = Sounds::Ready(Arc::new(Bank::new(bytes).map_err(|e| e.to_string())?));
            self.borrowed = Some(name);
        }
        Ok(())
    }

    /// To be called every frame. Returns something to tell the user, if anything went wrong.
    pub fn frame(&mut self, ed: &Editor, ctx: &Context) -> Option<String> {
        while let Ok(read) = self.rx.try_recv() {
            match read {
                Ok(bank) if matches!(self.sounds, Sounds::Coming) => self.sounds = Sounds::Ready(Arc::new(bank)),
                Ok(_) => {}
                Err(e) => {
                    self.sounds = Sounds::Unread;
                    self.stop();
                    return Some(e);
                }
            }
        }
        self.out.rest(ctx);
        let n = self.now.as_mut()?;
        if n.version != ed.doc.version() {
            self.stop();
            return None;
        }
        if n.state == State::Paused {
            return None;
        }
        // Touching the score while it plays takes playing there.
        if n.selection != ed.selection {
            n.selection = ed.selection;
            if ed.has_selection() {
                self.out.stop();
                self.play(ed, None);
            }
        }
        let n = self.now.as_mut()?;
        ctx.request_repaint();
        if n.state == State::Wanted {
            match &self.sounds {
                Sounds::Unread => {
                    self.sounds = Sounds::Coming;
                    output::read_sounds(self.tx.clone(), ctx.clone());
                }
                Sounds::Coming => {}
                Sounds::Ready(bank) => {
                    let shown = |part| !self.only_shown || ed.view.parts.contains(&part);
                    let heard = n.what.tracks.iter().map(|t| shown(t.staff.part)).collect();
                    let start = Start { bank: bank.clone(), what: n.what.clone(), from: n.at, speed: f64::from(self.speed), heard };
                    if let Err(e) = self.out.start(start) {
                        self.stop();
                        return Some(e);
                    }
                    n.state = State::Preparing;
                }
            }
            return None;
        }
        match self.out.status() {
            Status::Preparing => {}
            Status::At(s) => {
                n.at = s;
                n.state = State::Playing;
            }
            Status::Finished => self.stop(),
            #[cfg(not(target_arch = "wasm32"))]
            Status::Failed(e) => {
                self.stop();
                return Some(e);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Selection;
    use score::*;

    fn editor() -> Editor {
        Editor::new(Score::new("", vec![instrument("violin").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)))
    }

    #[test]
    fn playing_starts_from_what_is_selected_or_was_just_written() {
        let mut ed = editor();
        let staff = StaffId { part: 0, staff: 0 };
        assert_eq!(start_of(&ed), None);
        ed.selection = Selection::Measures { from: (staff, 2), to: (staff, 1) };
        assert_eq!(start_of(&ed), Some((1, Frac::ZERO)));
        ed.selection = Selection::None;
        ed.cursor = Loc { staff, measure: 0, voice: 0, at: Frac::ZERO };
        ed.start_writing();
        for step in [Step::C, Step::D, Step::E] {
            ed.type_step(step);
        }
        assert_eq!(start_of(&ed), Some((0, Frac::ZERO)));
        ed.type_step(Step::F);
        assert_eq!(ed.cursor.measure, 1);
        assert_eq!(start_of(&ed), Some((0, Frac::ZERO)), "the cursor's own measure is still empty");
        ed.stop_writing();
        ed.selection = Selection::None;
        let at = |n| Loc { staff, measure: 0, voice: 0, at: Frac::new(n, 4) };
        ed.selection = Selection::Span { from: at(2), to: at(1) };
        assert_eq!(start_of(&ed), Some((0, Frac::new(1, 4))));
    }

    #[test]
    fn an_edit_ends_playing_and_a_pause_keeps_the_place() {
        let mut ed = editor();
        let mut p = Playback::new();
        let ctx = Context::default();
        p.toggle(&ed);
        assert!(p.is_playing() && p.is_waiting());
        p.now.as_mut().unwrap().at = 3.0;
        p.toggle(&ed);
        assert!(!p.is_playing());
        assert_eq!(p.playhead(), Some(Playhead { measure: 1, at: 0.5, moving: false }));
        p.toggle(&ed);
        assert_eq!(p.now.as_ref().unwrap().at, 3.0);
        p.toggle(&ed);
        ed.selection = Selection::Measures { from: (StaffId { part: 0, staff: 0 }, 2), to: (StaffId { part: 0, staff: 0 }, 2) };
        p.toggle(&ed);
        assert_eq!(p.now.as_ref().unwrap().at, 4.0);
        ed.edit(|t| t.set_info(0, |i| i.rehearsal = Some("A".into())));
        assert_eq!(p.frame(&ed, &ctx), None);
        assert!(p.playhead().is_none());
    }
}

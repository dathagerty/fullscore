//! Playing the score: from where, how fast, and where it has got to. Reaching the loudspeakers
//! differs between desktop and browser, and is left to `Output`.

#[cfg(not(target_arch = "wasm32"))]
#[path = "desktop.rs"]
mod output;
#[cfg(target_arch = "wasm32")]
#[path = "browser.rs"]
mod output;

use crate::editor::{Editor, Selection};
use crate::take::{Heard, Take, now};
use eframe::egui::Context;
use output::Output;
use perform::Performance;
use score::*;
use sound::Bank;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// Seconds of music whose sounds must be ready before starting.
const LEAD: f64 = 2.0;

/// Seconds in which what is playing fades when something else starts.
const OVERLAP: f32 = 0.25;
/// Seconds after which a note written is no longer worth hearing, while sounds are being read.
const STALE: f64 = 1.0;
/// Longest a key is heard while recording, in seconds.
const HELD: f64 = 6.0;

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
    /// How loud each track is to be, 1 being as usual.
    levels: Vec<f32>,
    metronome: bool,
    /// Whether to count a measure first.
    count_in: bool,
    /// What to play over and over.
    passage: Option<(f64, f64)>,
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
    /// Whether notes are heard as they are written.
    pub hears: bool,
    metronome: bool,
    /// Whether a measure is counted before playing.
    pub counts_in: bool,
    /// Whether what is selected is played over and over.
    pub loops: bool,
    /// Notes to be heard as soon as there are sounds, and when they were written.
    wanted: Option<(Arc<Performance>, f64)>,
    /// Whether some are being heard now.
    hearing: bool,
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
    /// How loud each track was last said to be.
    levels: Vec<f32>,
    count_in: bool,
    /// What it was last told to play over and over.
    passage: Option<(f64, f64)>,
    /// From when to when there is to be played along with, if someone is.
    recording: Option<(f64, f64)>,
    heard: Option<Heard>,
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
        Selection::Dynamic(l) => Some((l.measure, l.at)),
        Selection::Slur(SlurId::Slur(l) | SlurId::Phrase(l) | SlurId::Leap(l, _)) => Some((l.measure, l.at)),
        Selection::Heading(id) => Some((id.measure, if let Heading::Pace { at, .. } = id.heading { at } else { Frac::ZERO })),
        Selection::None => None,
    }
}

/// What would be played over and over: whole measures or notes selected, but not a single one.
fn passage_of(ed: &Editor, what: &Performance) -> Option<(f64, f64)> {
    let s = ed.score();
    match ed.selection {
        Selection::Measures { .. } => {
            let (_, m) = ed.block()?;
            what.passage((m.start, Frac::ZERO), (m.end - 1, s.measures[m.end - 1].len()))
        }
        Selection::Span { from, to } => {
            let last = if (to.measure, to.at) < (from.measure, from.at) { from } else { to };
            what.passage(start_of(ed)?, (last.measure, last.at + s.event(last)?.dur.len()))
        }
        _ => None,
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
            hears: true,
            metronome: false,
            counts_in: false,
            loops: false,
            wanted: None,
            hearing: false,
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
        let (measure, at) = n.what.place(n.at);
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
        self.play(ed, paused, self.counts_in);
    }

    pub fn restart(&mut self, ed: &Editor) {
        self.play(ed, Some(0.0), self.counts_in);
    }

    fn play(&mut self, ed: &Editor, from: Option<f64>, count_in: bool) {
        let what = Arc::new(Performance::new(ed.score()));
        self.begin(ed, what, from, count_in, None);
    }

    /// Counts a measure, and then plays what there is to play along with, with the metronome.
    pub fn record(&mut self, ed: &Editor, take: &Take) {
        self.stop();
        self.begin(ed, take.what.clone(), Some(take.span().0), true, Some(take.span()));
    }

    fn begin(&mut self, ed: &Editor, what: Arc<Performance>, from: Option<f64>, count_in: bool, recording: Option<(f64, f64)>) {
        let at = from.or_else(|| start_of(ed).and_then(|(m, at)| what.first(m, at))).unwrap_or(0.0);
        self.now = Some(Now {
            what,
            version: ed.doc.version(),
            selection: ed.selection,
            cursor: ed.cursor,
            at,
            state: State::Wanted,
            levels: vec![],
            count_in,
            // This also keeps it going where there is nothing more to hear.
            passage: recording,
            recording,
            heard: None,
        });
    }

    /// Where it was heard to be at some moment, if it is playing.
    pub fn heard(&self) -> Option<Heard> {
        self.now.as_ref().filter(|n| n.state == State::Playing)?.heard
    }

    /// Whether as much has been recorded as there can be.
    pub fn is_full(&self) -> bool {
        self.now.as_ref().is_some_and(|n| n.recording.is_some_and(|r| n.at > r.1 - 1.0))
    }

    /// Lets a key be heard over what is playing, until it is let go.
    pub fn press(&mut self, ed: &Editor, loc: Loc, key: u8, pitch: Pitch) {
        if let (true, Sounds::Ready(bank)) = (self.hears, &self.sounds) {
            self.out.press(key, bank, Arc::new(Performance::held(ed.score(), loc, &[pitch], HELD)));
        }
    }
    pub fn let_go(&mut self, key: u8) {
        self.out.let_go(key);
    }

    pub fn all_let_go(&mut self) {
        (0..128).for_each(|k| self.out.let_go(k));
    }

    pub fn stop(&mut self) {
        self.out.stop();
        self.now = None;
        self.hearing = false;
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.out.set_speed(f64::from(speed));
    }

    pub fn metronome(&self) -> bool {
        self.metronome
    }
    pub fn set_metronome(&mut self, on: bool) {
        self.metronome = on;
        self.out.set_metronome(on);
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

    /// Lets notes be heard as they are written or touched, unless the score is playing.
    pub fn hear(&mut self, ed: &Editor, loc: Loc, pitches: &[Pitch], ctx: &Context) {
        if self.now.as_ref().is_some_and(|n| n.version != ed.doc.version()) {
            self.stop();
        }
        if self.hears && !self.is_playing() {
            self.wanted = Some((Arc::new(Performance::glimpse(ed.score(), loc, pitches)), ctx.input(|i| i.time)));
            self.hear_wanted(ctx);
        }
    }

    /// Plays one of the sounds of an instrument, whether or not it is in the score.
    pub fn listen(&mut self, instrument: Instrument, at: Pitch, ctx: &Context) {
        self.stop();
        let score = Score::new("", vec![instrument], 1, TimeSig::new(4, 4), Key::new(0));
        let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
        self.wanted = Some((Arc::new(Performance::glimpse(&score, loc, &[at])), ctx.input(|i| i.time)));
        self.hear_wanted(ctx);
    }

    fn hear_wanted(&mut self, ctx: &Context) {
        if self.is_playing() || self.wanted.as_ref().is_some_and(|w| ctx.input(|i| i.time) - w.1 > STALE) {
            self.wanted = None;
        }
        if self.wanted.is_some()
            && let Some(bank) = self.bank(ctx)
            && let Some((what, _)) = self.wanted.take()
        {
            // With no loudspeaker the play button says so; writing goes on in silence.
            self.hearing = self.out.start(Start { bank, what, from: 0.0, speed: 1.0, levels: vec![1.0], metronome: false, count_in: false, passage: None }).is_ok();
        }
        if self.hearing {
            match self.out.status() {
                Status::Preparing => ctx.request_repaint(),
                Status::At(_) => ctx.request_repaint_after(Duration::from_millis(200)),
                _ => {
                    self.out.stop();
                    self.hearing = false;
                }
            }
        }
    }

    /// The sounds, or if they haven't been read yet, sees to that.
    pub fn bank(&mut self, ctx: &Context) -> Option<Arc<Bank>> {
        match &self.sounds {
            Sounds::Ready(bank) => return Some(bank.clone()),
            Sounds::Coming => {}
            Sounds::Unread => {
                self.sounds = Sounds::Coming;
                output::read_sounds(self.tx.clone(), ctx.clone());
            }
        }
        None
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
        self.hear_wanted(ctx);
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
        if n.selection != ed.selection && n.recording.is_none() {
            n.selection = ed.selection;
            if ed.has_selection() {
                self.out.stop();
                self.play(ed, None, false);
            }
        }
        ctx.request_repaint();
        let n = self.now.as_mut()?;
        let shown = |part| !self.only_shown || ed.view.parts.contains(&part);
        let level = |part| if shown(part) { ed.score().gain(part) } else { 0.0 };
        let levels: Vec<f32> = n.what.tracks.iter().map(|t| level(t.staff.part)).collect();
        if n.levels != levels {
            if n.state != State::Wanted {
                self.out.set_levels(&levels);
            }
            n.levels = levels;
        }
        let passage = n.recording.or_else(|| passage_of(ed, &n.what).filter(|_| self.loops));
        if n.passage != passage {
            if n.state != State::Wanted {
                self.out.set_passage(passage);
            }
            n.passage = passage;
        }
        if n.state == State::Wanted {
            let bank = self.bank(ctx)?;
            let n = self.now.as_mut()?;
            let levels = n.levels.clone();
            self.hearing = false;
            if let Err(e) = self.out.start(Start { bank, what: n.what.clone(), from: n.at, speed: f64::from(self.speed), levels, metronome: self.metronome || n.recording.is_some(), count_in: n.count_in, passage: n.passage }) {
                self.stop();
                return Some(e);
            }
            n.state = State::Preparing;
            return None;
        }
        let n = self.now.as_mut()?;
        match self.out.status() {
            Status::Preparing => {}
            Status::At(s) => {
                // The end may be passed a little before word comes of going back.
                n.at = n.passage.filter(|p| s >= p.1).map_or(s, |p| p.0 + (s - p.1).min(p.1 - p.0 - 1e-6));
                n.heard = Some(Heard { when: now(), at: s, speed: f64::from(self.speed) });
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
    fn notes_are_heard_as_they_are_written_but_not_over_the_score() {
        let mut ed = editor();
        let mut p = Playback::new();
        let ctx = Context::default();
        ed.start_writing();
        ed.type_step(Step::C);
        let (loc, pitches) = ed.sounded.take().unwrap();
        p.hears = false;
        p.hear(&ed, loc, &pitches, &ctx);
        assert!(p.wanted.is_none());
        p.hears = true;
        p.toggle(&ed);
        p.hear(&ed, loc, &pitches, &ctx);
        assert!(p.wanted.is_none() && p.is_playing());
        ed.type_step(Step::D);
        p.hear(&ed, loc, &pitches, &ctx);
        assert!(p.wanted.is_some() && !p.is_playing(), "writing ends playing, and is heard");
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

    #[test]
    fn only_more_than_one_note_is_played_over_and_over() {
        let mut ed = editor();
        let staff = StaffId { part: 0, staff: 0 };
        let what = Performance::new(ed.score());
        let whole = what.clock.pace(0.0);
        assert_eq!(passage_of(&ed, &what), None);
        ed.selection = Selection::Measures { from: (staff, 2), to: (staff, 1) };
        assert_eq!(passage_of(&ed, &what), Some((whole, whole * 3.0)));
        ed.selection = Selection::None;
        ed.cursor = Loc { staff, measure: 0, voice: 0, at: Frac::ZERO };
        ed.start_writing();
        for step in [Step::C, Step::D, Step::E] {
            ed.type_step(step);
        }
        ed.stop_writing();
        let at = |n| Loc { staff, measure: 0, voice: 0, at: Frac::new(n, 4) };
        ed.selection = Selection::Span { from: at(2), to: at(1) };
        let what = Performance::new(ed.score());
        let (measure, from) = (what.passage((0, Frac::ZERO), (0, Frac::new(1, 1))).unwrap().1, passage_of(&ed, &what).unwrap());
        assert_eq!(from, (measure / 4.0, measure * 0.75));
    }
}

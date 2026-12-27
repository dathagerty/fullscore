//! Editing state and commands, independent of any widget.

use engrave::{Elem, Engraver, Flow, Layout, Sheets, View, slots};
use crate::sing::Singing;
use engrave::across;
use score::*;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Selection {
    #[default]
    None,
    /// One note of a chord, or a rest.
    Note(Elem),
    /// Consecutive events in one voice.
    Span { from: Loc, to: Loc },
    /// Whole measures over a block of staves. Corners in any order.
    Measures { from: (StaffId, usize), to: (StaffId, usize) },
    /// A hairpin or words.
    Direction(DirectionId),
    /// The dynamic of a note or rest.
    Dynamic(Loc),
    Slur(SlurId),
    /// A tempo, rehearsal mark, or something else above the staves.
    Heading(HeadingId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paper {
    /// For editing: endless, or wrapped to the window for a single part.
    Scroll,
    /// As it will print.
    Pages,
}

/// What was copied last.
#[derive(Clone, Debug)]
enum Copied {
    Measures(Clip),
    Notes(Excerpt),
    Dynamic(Dynamic),
}

pub struct Editor {
    pub doc: Document,
    pub view: View,
    pub paper: Paper,
    pub writing: bool,
    pub selection: Selection,
    /// Where the next note goes when writing without pointing.
    pub cursor: Loc,
    pub dur: Dur,
    /// The tuplet last asked for, to be asked for again.
    pub tuplet: Tuplet,
    pub rest: bool,
    pub chord: bool,
    /// Keys held on a MIDI keyboard, and those written in the chord they have begun.
    held: Vec<u8>,
    struck: Vec<u8>,
    /// Notes are written as graces of those already there.
    pub grace: bool,
    /// The next selection extends the current one, as if shift were held.
    pub extend: bool,
    /// The two notes that were chosen, in order, where selecting from one to the other, in another
    /// voice, took in whole measures.
    pair: Option<(Selection, Loc, Loc)>,
    /// Accidental for the next note only.
    pub accidental: Option<i8>,
    pub notice: Option<String>,
    /// Notes just written, moved or selected, as they sound, until someone has listened.
    pub sounded: Option<(Loc, Vec<Pitch>)>,
    /// Words are being typed.
    pub singing: Option<Singing>,
    clip: Option<Copied>,
    last: Option<Pitch>,
    engraver: Engraver,
    layout: Option<(LayoutKey, Layout)>,
    /// The condensed score is shown, to read and not to change. After it comes the paper as it was.
    condensed: Option<Paper>,
    /// The score that `layout` is of, if it was made for that.
    made: Option<Document>,
    space_mm: f32,
}

#[derive(Clone, PartialEq)]
struct LayoutKey {
    version: u64,
    view: View,
    paper: Paper,
    condensed: bool,
    width: f32,
}

/// A moment on a staff.
pub type Spot = (StaffId, usize, Frac);

/// Time on one staff, from one (measure, offset) to another.
type Stretch = (StaffId, (usize, Frac), (usize, Frac));

/// Where a grace note would go: at an index among those on one side of a note.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GracePlace {
    pub loc: Loc,
    pub id: GraceId,
    /// There is a grace here already, to change rather than push along.
    pub onto: bool,
}

const FIRST: StaffId = StaffId { part: 0, staff: 0 };

impl Editor {
    pub fn new(score: Score) -> Self {
        let view = View::full(&score, false);
        Editor {
            doc: Document::new(score),
            view,
            paper: Paper::Scroll,
            writing: false,
            selection: Selection::None,
            cursor: Loc { staff: FIRST, measure: 0, voice: 0, at: Frac::ZERO },
            dur: Dur::new(Base::Quarter),
            tuplet: Tuplet::TRIPLET,
            rest: false,
            chord: false,
            held: vec![],
            struck: vec![],
            grace: false,
            extend: false,
            pair: None,
            accidental: None,
            notice: None,
            sounded: None,
            singing: None,
            clip: None,
            last: None,
            engraver: Engraver::default(),
            layout: None,
            condensed: None,
            made: None,
            space_mm: 1.75,
        }
    }

    pub fn score(&self) -> &Score {
        self.doc.score()
    }

    /// Whether systems wrap to the window, making its width part of the layout.
    pub fn wraps(&self) -> bool {
        self.paper == Paper::Scroll && self.view.parts.len() == 1
    }

    /// The current layout, brought up to date. `width` is the window's, in staff spaces.
    pub fn layout(&mut self, width: f32) -> &Layout {
        self.laid_out(width).0
    }

    /// The layout along with the score it shows.
    pub fn laid_out(&mut self, width: f32) -> (&Layout, &Score) {
        let width = if self.wraps() { width.max(24.0) } else { 0.0 };
        let key = LayoutKey { version: self.doc.version(), view: self.view.clone(), paper: self.paper, condensed: self.is_condensed(), width };
        if self.layout.as_ref().is_none_or(|(k, _)| *k != key) {
            self.made = None;
            let layout = match self.paper {
                _ if self.is_condensed() => {
                    let (made, sheets) = condensed(self.doc.score(), self.view.concert);
                    self.made = Some(made);
                    self.space_mm = sheets.space_mm;
                    sheets.layout
                }
                Paper::Scroll if self.wraps() => self.engraver.layout(&self.doc, &self.view, Flow::Wrapped { width }),
                Paper::Scroll => self.engraver.layout(&self.doc, &self.view, Flow::Continuous),
                Paper::Pages => {
                    let sheets = sheets(&mut self.engraver, &self.doc, &self.view);
                    self.space_mm = sheets.space_mm;
                    sheets.layout
                }
            };
            self.layout = Some((key, layout));
        }
        (&self.layout.as_ref().expect("just laid out").1, self.made.as_ref().unwrap_or(&self.doc).score())
    }

    pub fn is_condensed(&self) -> bool {
        self.condensed.is_some()
    }

    /// Shows pairs of players on one staff, on pages.
    pub fn show_condensed(&mut self) {
        self.show_part(None);
        self.writing = false;
        self.selection = Selection::None;
        self.condensed = Some(std::mem::replace(&mut self.paper, Paper::Pages));
    }

    pub fn pdf(&mut self) -> Vec<u8> {
        if self.is_condensed() {
            let (made, sheets) = condensed(self.score(), self.view.concert);
            return engrave::pdf(&sheets, made.score());
        }
        engrave::pdf(&sheets(&mut self.engraver, &self.doc, &self.view), self.doc.score())
    }

    /// The pages of every part, as its player reads them.
    fn parts(&self) -> Vec<Sheets> {
        let parts = 0..self.score().parts.len();
        parts.map(|p| sheets(&mut Engraver::default(), &self.doc, &View { parts: vec![p], concert: false })).collect()
    }

    /// Every part, one after another.
    pub fn pdf_of_parts(&self) -> Vec<u8> {
        engrave::pdf_of_all(&self.parts(), self.score())
    }

    /// The full score and every part, each as a PDF with a name to go by.
    pub fn pdfs(&self) -> Vec<(String, Vec<u8>)> {
        let score = sheets(&mut Engraver::default(), &self.doc, &View::full(self.score(), self.view.concert));
        let mut out = vec![("00 Score".to_string(), engrave::pdf(&score, self.score()))];
        out.extend(self.parts().iter().enumerate().map(|(i, s)| (format!("{:02} {}", i + 1, s.name), engrave::pdf(s, self.score()))));
        out
    }

    /// Drops references to anything that no longer exists, after undo or structural edits.
    pub fn repair(&mut self) {
        let s = self.doc.score();
        self.view.parts.retain(|p| *p < s.parts.len());
        if self.view.parts.is_empty() {
            self.view = View::full(s, self.view.concert);
        }
        let staves = self.view.staves(s);
        let staff_ok = |id: StaffId| staves.contains(&id);
        let loc_ok = |l: Loc| staff_ok(l.staff) && l.measure < s.measures.len() && s.event(l).is_some();
        let keep = match self.selection {
            Selection::None => true,
            Selection::Note(e) => {
                loc_ok(e.loc)
                    && s.event(e.loc).is_some_and(|ev| match (e.pitch, e.grace) {
                        (Some(p), None) => ev.all_notes().any(|n| n.pitch == p),
                        (Some(p), Some(id)) => ev.grace(id).is_some_and(|g| g.pitches().any(|x| x == p)),
                        (None, _) => ev.is_rest(),
                    })
            }
            Selection::Span { from, to } => loc_ok(from) && loc_ok(to),
            Selection::Measures { from, to } => {
                staff_ok(from.0) && staff_ok(to.0) && from.1.max(to.1) < s.measures.len()
            }
            Selection::Direction(id) => staff_ok(id.staff) && s.direction(id).is_some(),
            Selection::Dynamic(l) => loc_ok(l) && s.moved(MarkId::Dynamic(l)).is_some(),
            Selection::Heading(id) => s.measures.get(id.measure).is_some_and(|m| m.has(id.heading)),
            Selection::Slur(id) => s.slur_ends(id).is_some_and(|(a, b)| loc_ok(a) && loc_ok(b)),
        };
        if !keep {
            self.selection = Selection::None;
        }
        if !staff_ok(self.cursor.staff) {
            self.cursor.staff = staves.first().copied().unwrap_or(FIRST);
        }
        let last = s.measures.len() - 1;
        if self.cursor.measure > last {
            self.cursor = Loc { measure: last, at: Frac::ZERO, ..self.cursor };
        }
        self.stay_on_staff();
        let s = self.doc.score();
        if self.cursor.at > s.measures[self.cursor.measure].len() {
            self.cursor.at = Frac::ZERO;
        }
    }

    /// Past the end of a divided passage, or before it, everybody reads from the first staff.
    fn stay_on_staff(&mut self) {
        self.cursor.staff = self.score().read_by(self.cursor.staff, self.cursor.measure);
    }

    pub fn undo(&mut self) {
        self.doc.undo();
        self.repair();
        self.sing_again();
    }
    pub fn redo(&mut self) {
        self.doc.redo();
        self.repair();
        self.sing_again();
    }

    /// Runs an edit, then makes sure selection and cursor still mean something.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut Tx) -> R) -> R {
        let r = self.doc.edit(f);
        self.repair();
        r
    }

    pub fn show_part(&mut self, part: Option<usize>) {
        if let Some(paper) = self.condensed.take() {
            self.paper = paper;
            self.selection = Selection::None;
        }
        self.view.parts = match part {
            Some(p) => vec![p],
            None => (0..self.score().parts.len()).collect(),
        };
        self.repair();
    }

    // Writing.

    /// The written pitch a tap at this staff step would give, accidental included. For unpitched
    /// percussion it is where the nearest sound goes, and of several there the last one used.
    pub fn written_at(&self, loc: Loc, grace: Option<GraceId>, diatonic: i32) -> Pitch {
        if let Some(d) = self.instrument(loc).nearest_drum(diatonic, self.last) {
            return d.at;
        }
        let implied = || self.score().implied_alter(loc, grace, diatonic, self.view.concert);
        Pitch::from_diatonic(diatonic, self.accidental.unwrap_or_else(implied))
    }

    pub fn instrument(&self, loc: Loc) -> &Instrument {
        self.score().parts[loc.staff.part].at(loc.measure)
    }

    pub fn last_written(&self) -> Option<Pitch> {
        self.last
    }

    pub fn has_pedal(&self) -> bool {
        self.instrument(self.cursor).has_pedal()
    }

    /// Whether the cursor is on unpitched percussion.
    pub fn on_kit(&self) -> bool {
        self.instrument(self.cursor).is_kit()
    }

    fn to_sounding(&self, loc: Loc, written: Pitch) -> Pitch {
        let (_, to_written) = self.score().written_key(loc.staff.part, loc.measure, self.view.concert);
        written.transpose(to_written.inverse())
    }

    /// Writes a note at a place on the staff, as the reader sees it.
    pub fn write(&mut self, loc: Loc, written: Pitch) {
        let pitch = self.to_sounding(loc, written);
        if !(0..=127).contains(&pitch.midi()) {
            return;
        }
        let onto = self.chord.then(|| self.score().event(loc)).flatten().filter(|e| !e.is_rest());
        if let Some(e) = onto {
            let len = e.dur.len();
            self.edit(|t| t.toggle_pitch(loc, pitch));
            self.cursor = self.after(loc, len);
            self.stay_on_staff();
        } else {
            let (dur, pitches) = (self.dur, if self.rest { vec![] } else { vec![pitch] });
            match self.edit(|t| t.enter(loc, dur, &pitches)) {
                Some(next) => {
                    self.cursor = next;
                    self.stay_on_staff();
                }
                None => {
                    self.notice = Some("That length doesn't fit there.".into());
                    return;
                }
            }
        }
        self.accidental = None;
        if !self.rest {
            self.last = Some(written);
        }
        self.selection = match self.score().event(loc) {
            Some(e) if e.is_rest() => Selection::Note(Elem::new(loc, None)),
            Some(e) if e.notes.iter().any(|n| n.pitch == pitch) => Selection::Note(Elem::new(loc, Some(pitch))),
            _ => Selection::None,
        };
        self.sound(Elem::new(loc, None));
    }

    /// Lets a note be heard, or a whole chord if no pitch is given.
    fn sound(&mut self, e: Elem) {
        let Some(event) = self.score().event(e.loc) else { return };
        let all = match e.grace {
            Some(id) => event.all_graces().find(|g| g.0 == id).map(|g| g.1.pitches().collect()).unwrap_or_default(),
            None => event.notes.iter().map(|n| n.pitch).collect(),
        };
        let pitches = e.pitch.map_or(all, |p| vec![p]);
        if !pitches.is_empty() {
            self.sounded = Some((e.loc, pitches));
        }
    }

    /// Writes a grace note, as the reader sees it, or adds to one while building chords.
    pub fn write_grace(&mut self, place: GracePlace, written: Pitch) {
        let GracePlace { loc, id, onto } = place;
        let pitch = self.to_sounding(loc, written);
        if !(0..=127).contains(&pitch.midi()) {
            return;
        }
        let chord = self.chord;
        let done = self.edit(|t| {
            t.set_graces(loc, id.after, |g| {
                match g.notes.get_mut(id.index).filter(|_| onto) {
                    Some(n) if !chord => n.notes = vec![Note::new(pitch)],
                    Some(n) => match n.notes.iter().position(|n| n.pitch == pitch) {
                        Some(i) => drop(n.notes.remove(i)),
                        None => n.notes.push(Note::new(pitch)),
                    },
                    None => add_grace(g, id, pitch),
                }
            })
        });
        if !done {
            self.notice = Some(BESIDE_A_NOTE.into());
            return;
        }
        self.accidental = None;
        self.last = Some(written);
        self.selection = Selection::Note(Elem { loc, grace: Some(id), pitch: Some(pitch) });
        self.repair();
        self.sound(Elem { loc, grace: Some(id), pitch: None });
    }

    /// Adds a grace a step above the selected note, or beside the selected grace, and selects it.
    pub fn add_grace(&mut self, after: bool) {
        let Selection::Note(e) = self.selection else {
            self.notice = Some(BESIDE_A_NOTE.into());
            return;
        };
        let Some(event) = self.score().event(e.loc) else { return };
        let count = event.graces(after).notes.len();
        let index = e.grace.filter(|g| g.after == after).map_or(count, |g| g.index + 1);
        let id = GraceId { after, index };
        let Some(near) = e.pitch.or(event.notes.last().map(|n| n.pitch)) else {
            self.notice = Some(BESIDE_A_NOTE.into());
            return;
        };
        let (_, to_written) = self.score().written_key(e.loc.staff.part, e.loc.measure, self.view.concert);
        // On a drum the usual one is a flam, on the same sound.
        let up = if self.instrument(e.loc).is_kit() { 0 } else { 1 };
        let line = near.transpose(to_written).diatonic() + up;
        let accidental = self.accidental.take();
        let written = if up == 0 { near } else { self.written_at(e.loc, Some(id), line) };
        self.accidental = accidental;
        self.write_grace(GracePlace { loc: e.loc, id, onto: false }, written);
    }

    /// Where a grace pressed for at `x` would go: before the next note, or, when only silence or
    /// the barline follows, after the last.
    pub fn grace_place(&mut self, width: f32, staff: StaffId, measure: usize, x: f32) -> Option<(GracePlace, f32)> {
        const NEAR: f32 = 0.5;
        let voice = self.cursor.voice;
        let (layout, score) = self.laid_out(width);
        let events = || with_onsets(score.voice(staff, measure, voice)).map(|(at, e)| (Loc { staff, measure, voice, at }, e));
        let centre = |loc, grace, pitch| layout.position(Elem { loc, grace, pitch: Some(pitch) }).map(|p| p.x);
        let of = |loc: Loc, e: &Event, after| -> Vec<(GraceId, f32)> {
            let mine = e.all_graces().filter(|g| g.0.after == after);
            mine.filter_map(|(id, g)| Some((id, centre(loc, Some(id), g.pitches().next()?)?))).collect()
        };
        let mut before: Option<(Loc, &Event, f32)> = None;
        let mut next: Option<(Loc, &Event, f32)> = None;
        for (loc, e) in events() {
            for (id, gx) in of(loc, e, false).into_iter().chain(of(loc, e, true)) {
                if (gx - x).abs() < NEAR {
                    return Some((GracePlace { loc, id, onto: true }, gx));
                }
            }
            let here = e.notes.first().and_then(|n| centre(loc, None, n.pitch));
            let here = here.or_else(|| layout.x_of(measure, loc.at))?;
            if here + NEAR < x {
                before = Some((loc, e, here));
            } else {
                next = next.or(Some((loc, e, here)));
            }
        }
        let trailing = before.filter(|(_, e, _)| !e.is_rest()).filter(|(loc, e, _)| {
            of(*loc, e, true).last().is_some_and(|g| x < g.1) || next.is_none_or(|n| n.1.is_rest())
        });
        let (loc, e, home, after) = match trailing {
            Some((loc, e, home)) => (loc, e, home, true),
            None => next.filter(|(_, e, _)| !e.is_rest()).map(|(loc, e, home)| (loc, e, home, false))?,
        };
        let index = of(loc, e, after).iter().filter(|g| g.1 < x).count();
        let x = if after { x.max(home + 1.4) } else { x.min(home - 1.2) };
        Some((GracePlace { loc, id: GraceId { after, index }, onto: false }, x))
    }

    /// Where a typed grace goes: after the selected one, or beside the selected note.
    fn typed_grace(&self) -> Option<GracePlace> {
        let (loc, grace) = match self.selection {
            Selection::Note(e) => (e.loc, e.grace),
            _ => (self.cursor, None),
        };
        let e = self.score().event(loc).filter(|e| !e.is_rest())?;
        Some(match grace {
            Some(id) if self.chord => GracePlace { loc, id, onto: true },
            Some(id) => GracePlace { loc, id: GraceId { index: id.index + 1, ..id }, onto: false },
            None => GracePlace { loc, id: GraceId { after: false, index: e.before.notes.len() }, onto: false },
        })
    }

    pub fn toggle_grace(&mut self) {
        self.grace = !self.grace;
        self.rest = false;
        if self.grace && self.typed_grace().is_none() {
            self.notice = Some("Touch beside a note to give it a grace note.".into());
        }
    }

    /// The group the selected grace is in, or the one before the selected note, if it has any.
    pub fn selected_graces(&self) -> Option<(Loc, bool, &Graces)> {
        let Selection::Note(e) = self.selection else { return None };
        let ev = self.score().event(e.loc)?;
        let after = e.grace.map_or(ev.before.notes.is_empty(), |g| g.after);
        Some((e.loc, after, ev.graces(after))).filter(|g| !g.2.notes.is_empty())
    }

    /// Changes something about the whole of that group.
    pub fn change_graces(&mut self, f: impl FnOnce(&mut Graces)) {
        if let Some((loc, after, _)) = self.selected_graces() {
            self.edit(|t| t.set_graces(loc, after, f));
        }
    }

    /// The selected grace, when note values are for it rather than for the next note.
    fn grace_in_hand(&self) -> Option<Dur> {
        let Selection::Note(Elem { loc, grace: Some(id), .. }) = self.selection else { return None };
        self.score().event(loc)?.grace(id).map(|g| g.dur).filter(|_| !self.writing || self.grace)
    }

    /// The note value in hand.
    pub fn shown_dur(&self) -> Dur {
        self.grace_in_hand().unwrap_or(self.dur)
    }

    fn after(&self, loc: Loc, len: Frac) -> Loc {
        let at = loc.at + len;
        if at >= self.score().measures[loc.measure].len() && loc.measure + 1 < self.score().measures.len() {
            Loc { measure: loc.measure + 1, at: Frac::ZERO, ..loc }
        } else {
            Loc { at, ..loc }
        }
    }

    /// Where typed notes go. Past the last measure, that is a new one.
    fn typing_place(&mut self) -> Loc {
        if let (true, Selection::Note(e)) = (self.chord, self.selection) {
            return e.loc;
        }
        let end = self.score().measures.len() - 1;
        if self.cursor.at >= self.score().measures[self.cursor.measure].len() {
            if self.cursor.measure == end {
                self.edit(|t| t.append_measures(1));
            }
            self.cursor = Loc { measure: self.cursor.measure + 1, at: Frac::ZERO, ..self.cursor };
        }
        self.cursor
    }

    /// Writes a note where typing goes, the pitch depending on the place.
    fn type_with(&mut self, written: impl FnOnce(&Editor, Loc, Option<GraceId>) -> Option<Pitch>) {
        let grace = if self.grace { self.typed_grace() } else { None };
        if self.grace && grace.is_none() {
            self.notice = Some(BESIDE_A_NOTE.into());
            return;
        }
        let loc = grace.map_or_else(|| self.typing_place(), |g| g.loc);
        match (written(self, loc, grace.map(|g| g.id)), grace) {
            (Some(p), Some(g)) => self.write_grace(g, p),
            (Some(p), None) => self.write(loc, p),
            (None, _) => {}
        }
    }

    /// Writes a note by letter, in the octave nearest the previous note. For percussion the letters
    /// are those of the treble clef.
    pub fn type_step(&mut self, step: Step) {
        self.type_with(|e, loc, grace| Some(e.lettered(loc, grace, step)));
    }

    fn lettered(&self, loc: Loc, grace: Option<GraceId>, step: Step) -> Pitch {
        let near = self.last.map_or_else(
            || self.score().clef_on(loc.staff, loc.measure, loc.at).top_line() - 4
                + 7 * i32::from(self.score().octave_on(loc.staff, loc.measure, loc.at)),
            Pitch::diatonic,
        );
        let up = (step as i32 - near).rem_euclid(7);
        let d = near + if up > 3 { up - 7 } else { up };
        let named = self.instrument(loc).kit.iter().map(|k| k.at.diatonic()).filter(|k| (k - d) % 7 == 0);
        let d = named.min_by_key(|k| (k - d).abs()).unwrap_or(d);
        self.written_at(loc, grace, d)
    }

    /// Writes a note from a piano key.
    pub fn type_key(&mut self, midi: i32) {
        self.type_with(|e, loc, _| {
            let (key, _) = e.score().written_key(loc.staff.part, loc.measure, e.view.concert);
            (!e.instrument(loc).is_kit()).then(|| Pitch::from_midi(midi, key))
        });
    }

    /// A key pressed on a MIDI keyboard. While writing it is written, joining any that are still held
    /// in one chord. Otherwise it is only heard.
    pub fn key_down(&mut self, key: u8) {
        if self.held.is_empty() {
            self.struck.clear();
        }
        let joins = !self.struck.is_empty();
        if !self.held.contains(&key) {
            self.held.push(key);
        }
        if !self.writing || self.singing.is_some() {
            self.struck.clear();
            return self.sound_held();
        }
        if self.struck.contains(&key) {
            // It is in the chord already.
            return self.sound_held();
        }
        let drum = self.instrument(self.cursor).kit.iter().find(|d| d.key == key).map(|d| d.at);
        let before = self.doc.version();
        let chord = self.chord;
        self.chord |= joins;
        match drum {
            Some(at) if self.on_kit() => self.type_drum(at),
            _ if self.on_kit() => self.notice = Some(format!("{} has no sound on that key.", self.instrument(self.cursor).name)),
            _ => self.type_key(key.into()),
        }
        self.chord = chord;
        // Where the first of a chord didn't fit, the others mustn't join the note before.
        if self.doc.version() != before {
            self.struck.push(key);
        }
    }

    pub fn key_up(&mut self, key: u8) {
        self.held.retain(|k| *k != key);
    }

    pub fn keys_up(&mut self) {
        self.held.clear();
    }

    /// What a key plays in a measure of a staff. Percussion has no sound on some.
    pub fn key_pitch(&self, staff: StaffId, measure: usize, key: u8) -> Option<Pitch> {
        key_pitch(self.score(), staff, measure, key, self.view.concert)
    }

    /// Where recording would start: the voice and measure of the cursor or of what is selected.
    pub fn recording_place(&self) -> Option<(StaffId, usize, usize)> {
        if self.writing {
            return Some((self.cursor.staff, self.cursor.voice, self.cursor.measure));
        }
        if let Some((staves, measures)) = self.block() {
            let voice = if let Selection::Note(Elem { loc, .. }) | Selection::Span { from: loc, .. } = self.selection { loc.voice } else { 0 };
            return Some((*staves.first()?, voice, measures.start));
        }
        // With one staff shown there is nothing to choose.
        match self.view.staves(self.score())[..] {
            [only] => Some((only, 0, 0)),
            _ => None,
        }
    }

    /// Writes down what was recorded, and selects it.
    pub fn write_take(&mut self, staff: StaffId, voice: usize, first: usize, struck: &[Struck], shortest: Base) -> bool {
        if self.score().parts.get(staff.part).is_none_or(|p| staff.staff >= p.staves.len()) || first >= self.score().measures.len() {
            return false;
        }
        let concert = self.view.concert;
        let pitch = |s: &Score, m: usize, key: u8| key_pitch(s, staff, m, key, concert);
        let Some(last) = self.edit(|t| t.write_take(staff, voice, first, struck, shortest, &pitch)) else { return false };
        self.stop_writing();
        self.selection = Selection::Measures { from: (staff, first), to: (staff, last) };
        self.cursor = Loc { staff, measure: first, voice, at: Frac::ZERO };
        true
    }

    /// Lets the held keys be heard on the instrument under the cursor.
    fn sound_held(&mut self) {
        let loc = self.cursor;
        let pitches: Vec<Pitch> = self.held.iter().filter_map(|k| self.key_pitch(loc.staff, loc.measure, *k)).collect();
        if !pitches.is_empty() {
            self.sounded = Some((loc, pitches));
        }
    }

    /// Writes one of the sounds of unpitched percussion.
    pub fn type_drum(&mut self, at: Pitch) {
        self.type_with(|e, loc, _| e.instrument(loc).drum(at).map(|d| d.at));
    }

    pub fn type_rest(&mut self) {
        let loc = self.typing_place();
        let dur = self.dur;
        match self.edit(|t| t.enter(loc, dur, &[])) {
            Some(next) => {
                self.cursor = next;
                self.stay_on_staff();
                self.selection = Selection::None;
            }
            None => self.notice = Some("That length doesn't fit there.".into()),
        }
    }

    /// Goes back one event and silences it.
    pub fn backspace(&mut self) {
        if matches!(self.selection, Selection::Note(Elem { grace: Some(_), .. })) {
            return self.delete();
        }
        self.move_cursor(-1);
        let loc = self.cursor;
        self.edit(|t| t.delete(loc));
        self.selection = Selection::None;
    }

    pub fn start_writing(&mut self) {
        self.writing = true;
        if let Selection::Note(Elem { loc, .. }) | Selection::Span { from: loc, .. } | Selection::Dynamic(loc) = self.selection {
            self.cursor = loc;
        } else if let Selection::Measures { from, to } = self.selection {
            let staff = from.0.min(to.0);
            self.cursor = Loc { staff, measure: from.1.min(to.1), at: Frac::ZERO, voice: self.cursor.voice };
        } else if let Selection::Slur(SlurId::Slur(loc) | SlurId::Phrase(loc) | SlurId::Leap(loc, _)) = self.selection {
            self.cursor = loc;
        } else if let Selection::Heading(id) = self.selection {
            self.cursor = Loc { measure: id.measure, at: Frac::ZERO, ..self.cursor };
        } else if let Selection::Direction(id) = self.selection {
            self.cursor = Loc { staff: id.staff, measure: id.measure, at: Frac::ZERO, voice: self.cursor.voice };
        }
        self.extend = false;
        self.repair();
    }

    pub fn stop_writing(&mut self) {
        self.writing = false;
        self.accidental = None;
        self.chord = false;
        self.grace = false;
        self.rest = false;
    }

    pub fn move_cursor(&mut self, by: i32) {
        let c = self.cursor;
        let here = slots(self.score(), c.staff, c.measure, c.voice, self.dur);
        if by > 0 {
            match here.iter().find(|a| **a > c.at) {
                Some(at) => self.cursor.at = *at,
                None if c.measure + 1 < self.score().measures.len() => {
                    self.cursor = Loc { measure: c.measure + 1, at: Frac::ZERO, ..c };
                }
                None => {}
            }
        } else {
            match here.iter().rev().find(|a| **a < c.at) {
                Some(at) => self.cursor.at = *at,
                None if c.measure > 0 => {
                    let measure = c.measure - 1;
                    let at = slots(self.score(), c.staff, measure, c.voice, self.dur).pop().unwrap_or_default();
                    self.cursor = Loc { measure, at, ..c };
                }
                None => {}
            }
        }
        self.stay_on_staff();
    }

    pub fn move_staff(&mut self, by: i32) {
        let c = self.cursor;
        // Pages may leave some out.
        let shown = |s: &StaffId| *s == c.staff || self.layout.as_ref().is_none_or(|(_, l)| l.shows(*s, c.measure));
        let staves: Vec<StaffId> = self.view.staves(self.score()).into_iter().filter(shown).collect();
        if let Some(i) = staves.iter().position(|s| *s == self.cursor.staff) {
            let j = (i as i32 + by).clamp(0, staves.len() as i32 - 1) as usize;
            self.cursor.staff = staves[j];
            self.last = None;
        }
    }

    pub fn set_voice(&mut self, voice: usize) {
        self.cursor.voice = voice;
    }

    /// Picks a note value; outside writing it also changes the selected note. A selected grace
    /// takes it along with its neighbours.
    pub fn set_dur(&mut self, dur: Dur) {
        if self.grace_in_hand().is_some() {
            return self.change_graces(|g| g.notes.iter_mut().for_each(|n| n.dur = Dur { tuplet: None, ..dur }));
        }
        self.dur = dur;
        if self.writing {
            return;
        }
        if let Selection::Note(e) = self.selection
            && !self.edit(|t| t.retime(e.loc, dur))
            && self.score().event(e.loc).is_some_and(|ev| ev.dur != dur)
        {
            self.notice = Some("That length doesn't fit there.".into());
        }
    }
    pub fn set_base(&mut self, base: Base) {
        // Dots on the shortest value would need shorter ones still.
        let now = self.shown_dur();
        let dots = if base >= Base::N64 { 0 } else { now.dots };
        self.set_dur(Dur { base, dots, ..now });
    }
    pub fn toggle_dot(&mut self) {
        let now = self.shown_dur();
        if now.base < Base::N64 {
            self.set_dur(Dur { dots: u8::from(now.dots == 0), ..now });
        }
    }
    pub fn toggle_tuplet(&mut self) {
        self.set_tuplet(if self.dur.tuplet.is_some() { None } else { Some(self.tuplet) });
    }

    /// Makes what is written next a tuplet, or stops. Outside writing it divides the selected note,
    /// or changes the tuplet it is in.
    pub fn set_tuplet(&mut self, tuplet: Option<Tuplet>) {
        self.tuplet = tuplet.unwrap_or(self.tuplet);
        if let (false, Selection::Note(e)) = (self.writing, self.selection) {
            if self.score().event(e.loc).is_none_or(|ev| ev.dur.tuplet == tuplet) {
                return;
            }
            let Some(loc) = self.edit(|t| t.set_tuplet(e.loc, tuplet)) else {
                self.notice = Some("That length can't be divided that way.".into());
                return;
            };
            let Some((dur, top)) = self.score().event(loc).map(|e| (e.dur, e.notes.last().map(|n| n.pitch))) else { return };
            self.dur = dur;
            self.selection = Selection::Note(Elem::new(loc, top));
            self.cursor = Loc { voice: self.cursor.voice, ..loc };
            return;
        }
        self.dur = Dur { tuplet, dots: 0, ..self.dur };
    }

    // Selecting.

    pub fn select(&mut self, e: Elem, extend: bool) {
        let extend = extend || std::mem::take(&mut self.extend);
        let start = match self.selection {
            Selection::Note(s) => Some(s.loc),
            Selection::Span { from, .. } => Some(from),
            _ => None,
        };
        self.selection = match start {
            Some(s) if extend && s.staff == e.loc.staff && s.voice == e.loc.voice && s != e.loc => {
                let (from, to) = if (s.measure, s.at) < (e.loc.measure, e.loc.at) { (s, e.loc) } else { (e.loc, s) };
                Selection::Span { from, to }
            }
            Some(s) if extend => {
                let all = Selection::Measures { from: (s.staff, s.measure), to: (e.loc.staff, e.loc.measure) };
                let ordered = (s.measure, s.at) <= (e.loc.measure, e.loc.at);
                self.pair = Some(if ordered { (all, s, e.loc) } else { (all, e.loc, s) });
                all
            }
            _ => {
                if let Some(ev) = self.score().event(e.loc) {
                    self.dur = ev.dur;
                }
                self.sound(e);
                Selection::Note(e)
            }
        };
        self.cursor = e.loc;
    }

    /// Puts the cursor at the start of a measure, on the staff it is on, and selects that measure.
    pub fn go_to(&mut self, measure: usize) {
        let staff = self.cursor.staff;
        let staff = Some(staff).filter(|s| self.view.parts.contains(&s.part)).or_else(|| self.view.staves(self.score()).first().copied()).unwrap_or(staff);
        self.extend = false;
        if self.writing {
            self.cursor = Loc { staff, measure, at: Frac::ZERO, voice: self.cursor.voice };
        } else {
            self.select_measure(staff, measure, false);
        }
    }

    pub fn select_measure(&mut self, staff: StaffId, measure: usize, extend: bool) {
        let extend = extend || std::mem::take(&mut self.extend);
        let to = (staff, measure);
        let from = match self.selection {
            Selection::Measures { from, .. } if extend => from,
            Selection::Note(Elem { loc, .. }) | Selection::Span { from: loc, .. } if extend => (loc.staff, loc.measure),
            _ => to,
        };
        self.selection = Selection::Measures { from, to };
        self.cursor = Loc { staff, measure, at: Frac::ZERO, voice: self.cursor.voice };
    }

    /// Selects the next or previous event in the same voice.
    pub fn select_beside(&mut self, by: i32) {
        if self.nudge(by * 5, 0) {
            return;
        }
        let Selection::Note(e) = self.selection else { return };
        let s = self.score();
        // Graces and their note, in the order they are read.
        let within = |loc: Loc| -> Vec<Elem> {
            let Some(ev) = s.event(loc) else { return vec![] };
            let small = |after| {
                let mine = ev.all_graces().filter(move |g| g.0.after == after);
                mine.map(move |(id, g)| Elem { loc, grace: Some(id), pitch: g.pitches().last() })
            };
            let note = Elem::new(loc, ev.notes.last().map(|n| n.pitch));
            small(false).chain([note]).chain(small(true)).collect()
        };
        let here = within(e.loc);
        if let Some(i) = here.iter().position(|x| x.grace == e.grace)
            && let Some(x) = i.checked_add_signed(by as isize).and_then(|i| here.get(i))
        {
            let x = *x;
            return self.select(x, false);
        }
        let next = if by > 0 {
            s.next_event(e.loc).map(|n| n.0)
        } else {
            let before = |m: usize, end: Frac| {
                with_onsets(s.voice(e.loc.staff, m, e.loc.voice)).map(|x| x.0).filter(|at| *at < end).last()
            };
            let here = before(e.loc.measure, e.loc.at).map(|at| Loc { at, ..e.loc });
            here.or_else(|| {
                let measure = e.loc.measure.checked_sub(1)?;
                Some(Loc { measure, at: before(measure, s.measures[measure].len())?, ..e.loc })
            })
        };
        let there = next.map(within).unwrap_or_default();
        if let Some(x) = if by > 0 { there.first() } else { there.last() } {
            let x = *x;
            self.select(x, false);
        }
    }

    pub fn select_all(&mut self) {
        let staves = self.view.staves(self.score());
        if let (Some(a), Some(b)) = (staves.first(), staves.last()) {
            self.selection = Selection::Measures { from: (*a, 0), to: (*b, self.score().measures.len() - 1) };
        }
    }

    /// The block of staves and measures selected, or those the selected notes are in.
    pub fn block(&self) -> Option<(Vec<StaffId>, std::ops::Range<usize>)> {
        let (from, to) = match self.selection {
            Selection::None => return None,
            Selection::Note(e) => ((e.loc.staff, e.loc.measure), (e.loc.staff, e.loc.measure)),
            Selection::Span { from, to } => ((from.staff, from.measure), (to.staff, to.measure)),
            Selection::Measures { from, to } => (from, to),
            Selection::Direction(id) => ((id.staff, id.measure), (id.staff, id.measure)),
            Selection::Dynamic(l) => ((l.staff, l.measure), (l.staff, l.measure)),
            Selection::Heading(id) => {
                let first = *self.view.staves(self.score()).first()?;
                ((first, id.measure), (first, id.measure))
            }
            Selection::Slur(id) => self.score().slur_ends(id).map(|(a, b)| ((a.staff, a.measure), (b.staff, b.measure)))?,
        };
        let (a, b) = (from.0.min(to.0), from.0.max(to.0));
        let measures = from.1.min(to.1)..from.1.max(to.1) + 1;
        let there = |s: &StaffId| measures.clone().any(|m| self.score().is_there(*s, m));
        let staves = self.view.staves(self.score()).into_iter().filter(|s| (a..=b).contains(s) && there(s)).collect();
        Some((staves, measures))
    }

    /// The staff and measures a cue would be for.
    pub fn cue_place(&self) -> (StaffId, std::ops::Range<usize>) {
        let block = self.block().and_then(|(staves, ms)| Some((*staves.first()?, ms)));
        block.unwrap_or((self.cursor.staff, self.cursor.measure..self.cursor.measure + 1))
    }

    /// Staves that play where a cue would be, with their names.
    pub fn cues_to_offer(&self) -> Vec<(StaffId, String)> {
        let (staff, span) = self.cue_place();
        let s = self.score();
        let plays = |id: &StaffId| span.clone().any(|m| s.staff_measure(*id, m).voices.iter().flatten().any(|e| !e.is_rest()));
        let name = |id: StaffId| {
            let name = &s.parts[id.part].at(span.start).name;
            match (s.parts[id.part].staves.len(), id.staff) {
                (1, _) => name.clone(),
                (_, n) => format!("{name}, staff {}", n + 1),
            }
        };
        s.staff_ids().filter(|id| id.part != staff.part).filter(plays).map(|id| (id, name(id))).collect()
    }

    /// Every selected event.
    pub(crate) fn events(&self) -> Vec<Loc> {
        let s = self.score();
        match self.selection {
            Selection::None | Selection::Direction(_) | Selection::Dynamic(_) | Selection::Slur(_) | Selection::Heading(_) => vec![],
            Selection::Note(e) => vec![e.loc],
            Selection::Span { from, to } => {
                let mut out = vec![from];
                let mut at = from;
                while at != to
                    && let Some((next, _)) = s.next_event(at)
                {
                    out.push(next);
                    at = next;
                }
                out
            }
            Selection::Measures { .. } => {
                let Some((staves, measures)) = self.block() else { return vec![] };
                let mut out = Vec::new();
                for staff in staves {
                    for measure in measures.clone() {
                        for voice in 0..VOICES {
                            let v = with_onsets(s.voice(staff, measure, voice));
                            out.extend(v.map(|(at, _)| Loc { staff, measure, voice, at }));
                        }
                    }
                }
                out
            }
        }
    }

    /// The selected measures of each staff in which it does nothing.
    fn silent_measures(&self) -> Vec<(StaffId, usize)> {
        let Some((staves, measures)) = self.block().filter(|_| matches!(self.selection, Selection::Measures { .. })) else { return vec![] };
        let all = staves.into_iter().flat_map(|s| measures.clone().map(move |m| (s, m)));
        all.filter(|(s, m)| self.score().staff_measure(*s, *m).is_silent()).collect()
    }

    /// Selected notes: one of a chord, or every note of every event, graces included.
    fn notes(&self) -> Vec<(Loc, Option<GraceId>, Pitch)> {
        if let Selection::Note(e) = self.selection {
            return e.pitch.map(|p| (e.loc, e.grace, p)).into_iter().collect();
        }
        let mut out = Vec::new();
        for l in self.events() {
            let Some(e) = self.score().event(l) else { continue };
            out.extend(e.all_notes().map(|n| (l, None, n.pitch)));
            out.extend(e.all_graces().flat_map(|(id, g)| g.pitches().map(move |p| (l, Some(id), p))));
        }
        out
    }

    pub fn has_selection(&self) -> bool {
        self.selection != Selection::None
    }

    // Changing what is selected.

    pub fn delete(&mut self) {
        match self.selection {
            Selection::Measures { .. } => {
                if let Some((staves, measures)) = self.block() {
                    self.edit(|t| t.clear(&staves, measures));
                }
            }
            Selection::Note(Elem { loc, grace: None, pitch: Some(p) }) => {
                self.edit(|t| t.toggle_pitch(loc, p));
            }
            Selection::Note(Elem { loc, grace: Some(id), pitch: Some(p) }) => {
                self.edit(|t| t.set_graces(loc, id.after, |g| g.notes[id.index].notes.retain(|n| n.pitch != p)));
                // On to what is left of it, else the one before, else the note.
                let Some(e) = self.score().event(loc) else { return };
                let mut near = [Some(id.index), id.index.checked_sub(1)].into_iter().flatten();
                let near = near.find_map(|index| {
                    let id = GraceId { index, ..id };
                    Some((id, e.grace(id)?.pitches().last()?))
                });
                self.selection = match near {
                    Some((id, p)) => Selection::Note(Elem { loc, grace: Some(id), pitch: Some(p) }),
                    None => Selection::Note(Elem::new(loc, e.notes.last().map(|n| n.pitch))),
                };
            }
            Selection::Direction(id) => {
                self.edit(|t| t.remove_direction(id));
                // Another mark may have moved into its place.
                self.selection = Selection::None;
            }
            Selection::Dynamic(l) => {
                self.edit(|t| t.set_dynamic(l, None));
                self.selection = Selection::None;
            }
            Selection::Heading(id) => {
                self.edit(|t| t.set_info(id.measure, |i| i.remove(id.heading)));
                self.selection = Selection::None;
            }
            Selection::Slur(id) => {
                self.edit(|t| t.remove_slur(id));
                self.selection = Selection::None;
            }
            _ => {
                let locs = self.events();
                self.edit(|t| locs.iter().for_each(|l| { t.delete(*l); }));
            }
        }
    }

    /// Applies a pitch change to every selected note, as one step.
    fn repitch(&mut self, f: impl Fn(&Editor, Loc, Pitch) -> Pitch) {
        let change = |(l, g, p)| ((l, g), p, f(self, l, p));
        let mut changes: Vec<((Loc, Option<GraceId>), Pitch, Pitch)> =
            self.notes().into_iter().map(change).filter(|c| (0..=127).contains(&c.2.midi())).collect();
        // Within a chord, move the leading note first so that none collide. Across time, go
        // forwards: moving the start of a tie takes the rest with it.
        if changes.iter().any(|c| c.2.midi() > c.1.midi()) {
            changes.chunk_by_mut(|a, b| a.0 == b.0).for_each(<[_]>::reverse);
        }
        let follow = match (self.selection, changes.first()) {
            (Selection::Note(e), Some(c)) => Some(Elem { pitch: Some(c.2), ..e }),
            _ => None,
        };
        let done = self.doc.edit(|t| {
            let mut any = false;
            for &((l, grace), from, to) in &changes {
                // A tied note may have moved already, along with the one before it.
                any |= from != to
                    && match grace {
                        None => t.repitch(l, from, to),
                        Some(id) => t.repitch_grace(l, id, from, to),
                    };
            }
            any
        });
        if let (true, Some(e)) = (done, follow) {
            self.selection = Selection::Note(e);
            self.last = e.pitch.map(|p| {
                let (_, w) = self.score().written_key(e.loc.staff.part, e.loc.measure, self.view.concert);
                p.transpose(w)
            });
        }
        // Of many, the first is enough to tell by.
        if let (true, Some(first)) = (done, changes.first()) {
            let together = changes.iter().filter(|c| c.0 == first.0).map(|c| c.2);
            self.sounded = Some((first.0.0, together.collect()));
        }
        self.repair();
    }

    /// The mark that is selected.
    pub fn mark(&self) -> Option<MarkId> {
        match self.selection {
            Selection::Direction(id) => Some(MarkId::Direction(id)),
            Selection::Dynamic(l) => Some(MarkId::Dynamic(l)),
            Selection::Slur(id) => Some(MarkId::Slur(id)),
            Selection::Heading(id) => Some(MarkId::Heading(id)),
            _ => None,
        }
    }

    /// How far the selected mark was moved by hand, where it is shown now.
    pub fn mark_moved(&self) -> Option<[i16; 2]> {
        Some(self.score().moved(self.mark()?)?.of(self.view.part().is_some()))
    }

    /// Moves the selected mark so far from its own place. `on` says that this goes on from the edit
    /// before, as part of one step. Returns whether anything changed.
    pub fn move_mark_to(&mut self, to: [i16; 2], on: bool) -> bool {
        let (Some(id), Some(old)) = (self.mark(), self.mark_moved()) else { return false };
        let part = self.view.part().is_some();
        let f = |t: &mut Tx| t.move_mark(id, part, to);
        if on { self.doc.edit_on(f) } else { self.doc.edit(f) }
        self.mark_moved() != Some(old)
    }

    /// The selected line, if it is one that lasts, and when it starts and ends.
    pub fn line_selected(&self) -> Option<(DirectionId, [(usize, Frac); 2])> {
        let Selection::Direction(id) = self.selection else { return None };
        let d = self.score().direction(id)?;
        let from = (id.measure, d.at);
        Some((id, [from, self.score().later(from, d.kind.len()?)]))
    }

    /// Has the selected line start or end at another moment. As for [`Editor::move_mark_to`].
    pub fn pull_line_to(&mut self, end: bool, to: (usize, Frac), on: bool) -> bool {
        let Some((id, mut ends)) = self.line_selected() else { return false };
        let old = self.line_selected();
        ends[usize::from(end)] = to;
        let f = |t: &mut Tx| t.set_line(id, ends[0], ends[1]);
        let now = if ends[0] >= ends[1] || old == Some((id, ends)) {
            None
        } else if on {
            self.doc.edit_on(f)
        } else {
            self.doc.edit(f)
        };
        if let Some(id) = now {
            self.selection = Selection::Direction(id);
        }
        self.line_selected() != old
    }

    /// How the selected slur was pulled into shape, where it is shown now.
    pub fn slur_bend(&self) -> Option<Bend> {
        let Selection::Slur(id) = self.selection else { return None };
        Some(self.score().slur_shape(id).bends.of(self.view.part().is_some()))
    }

    /// Pulls the selected slur into shape. As for [`Editor::move_mark_to`].
    pub fn bend_slur_to(&mut self, to: Bend, on: bool) -> bool {
        let (Selection::Slur(id), Some(old)) = (self.selection, self.slur_bend()) else { return false };
        let part = self.view.part().is_some();
        let f = |t: &mut Tx| t.bend_slur(id, part, to);
        if on { self.doc.edit_on(f) } else { self.doc.edit(f) }
        self.slur_bend() != Some(old)
    }

    /// The staff that can be moved, with whole measures of it alone selected: by one of them for the
    /// line it is on, or on what isn't pages everywhere.
    pub fn staff_to_move(&self) -> Option<(StaffId, usize)> {
        match self.selection {
            Selection::Measures { from, to } if from.0 == to.0 => Some((from.0, from.1.min(to.1))),
            _ => None,
        }
    }

    fn room_at(&self, measure: usize) -> Option<usize> {
        (self.paper == Paper::Pages).then_some(measure)
    }

    /// How far it was moved down.
    pub fn staff_moved(&self) -> Option<i16> {
        let (staff, m) = self.staff_to_move()?;
        Some(self.score().room(staff, self.room_at(m)).of(self.view.part().is_some()))
    }

    /// Moves it. As for [`Editor::move_mark_to`].
    pub fn move_staff_to(&mut self, to: i16, on: bool) -> bool {
        let (Some((staff, m)), Some(old)) = (self.staff_to_move(), self.staff_moved()) else { return false };
        let (at, part) = (self.room_at(m), self.view.part().is_some());
        let f = |t: &mut Tx| t.set_room(staff, at, part, to);
        if on { self.doc.edit_on(f) } else { self.doc.edit(f) }
        self.staff_moved() != Some(old)
    }

    /// Whether what is selected was moved by hand.
    pub fn is_moved(&self) -> bool {
        self.staff_moved().is_some_and(|r| r != 0) || self.mark_moved().is_some_and(|m| m != [0, 0]) || self.slur_bend().is_some_and(|b| b != Bend::default())
    }

    pub fn put_back(&mut self) {
        if !self.bend_slur_to(Bend::default(), false) && !self.move_staff_to(0, false) {
            self.move_mark_to([0, 0], false);
        }
    }

    /// Moves the selected mark a little, in tenths of a space to the right and up. Returns whether
    /// there is one.
    pub fn nudge(&mut self, right: i32, up: i32) -> bool {
        if let Some(b) = self.slur_bend() {
            let by = |[x, y]: [i16; 2]| [x + right as i16, y + up as i16];
            self.bend_slur_to(Bend { start: by(b.start), end: by(b.end), ..b }, false);
            return true;
        }
        let Some([x, y]) = self.mark_moved() else { return false };
        self.move_mark_to([x + right as i16, y + up as i16], false);
        true
    }

    /// Moves notes along the staff, staying in the key, or to the next sound of a kit. Marks move
    /// half a space.
    pub fn step(&mut self, by: i32) {
        if self.nudge(0, by * 5) {
            return;
        }
        self.repitch(|e, l, p| {
            if let Some(d) = e.instrument(l).drum_beside(p, by) {
                return d.at;
            }
            let (key, w) = e.score().written_key(l.staff.part, l.measure, e.view.concert);
            let d = p.transpose(w).diatonic() + by;
            let natural = Pitch::from_diatonic(d, 0);
            Pitch::from_diatonic(d, key.alter(natural.step)).transpose(w.inverse())
        });
    }
    pub fn semitone(&mut self, by: i32) {
        if self.nudge(0, by * 5) {
            return;
        }
        self.repitch(|e, l, p| {
            if let Some(d) = e.instrument(l).drum_beside(p, by) {
                return d.at;
            }
            let (key, w) = e.score().written_key(l.staff.part, l.measure, e.view.concert);
            Pitch::from_midi(p.transpose(w).midi() + by, key).transpose(w.inverse())
        });
    }
    pub fn octave(&mut self, by: i32) {
        if self.nudge(0, by * 20) {
            return;
        }
        self.repitch(|e, l, p| if e.instrument(l).is_kit() { p } else { Pitch { octave: p.octave + by as i8, ..p } });
    }

    /// Moves what is selected by an interval, spelled as that interval is. Whole measures take their
    /// chord symbols with them.
    pub fn transpose(&mut self, by: Interval) {
        match (self.selection, self.block()) {
            (Selection::Measures { .. }, Some((staves, span))) => {
                self.edit(|t| t.transpose(&staves, span, by));
                self.repair();
            }
            _ => self.repitch(|e, l, p| if e.instrument(l).is_kit() { p } else { p.transpose(by) }),
        }
    }

    /// Gives the selected notes their other name, as A flat for G sharp. Those without an accidental
    /// change only when nothing else is selected.
    pub fn respell(&mut self) {
        let one = self.notes().len() == 1;
        self.repitch(|e, l, p| {
            let (_, w) = e.score().written_key(l.staff.part, l.measure, e.view.concert);
            let written = p.transpose(w);
            let other = written.respelled().filter(|_| !e.instrument(l).is_kit() && (one || written.alter != 0));
            other.map_or(p, |o| o.transpose(w.inverse()))
        });
    }

    /// Sets the accidental of the next note when writing, else of the selected notes.
    pub fn accidental(&mut self, alter: i8) {
        if self.writing {
            if self.on_kit() {
                return;
            }
            self.accidental = if self.accidental == Some(alter) { None } else { Some(alter) };
        } else {
            self.repitch(|e, l, p| {
                if e.instrument(l).is_kit() {
                    return p;
                }
                let (_, w) = e.score().written_key(l.staff.part, l.measure, e.view.concert);
                Pitch { alter, ..p.transpose(w) }.transpose(w.inverse())
            });
        }
    }

    /// The selected notes that can say more than their pitch, which those of a kit don't.
    fn pitched(&self) -> Vec<(Loc, Option<GraceId>, Pitch)> {
        let mut notes = self.notes();
        notes.retain(|(l, ..)| !self.instrument(*l).is_kit());
        notes
    }

    /// How the first selected note's accidental is shown, if it can be chosen.
    pub fn reminder(&self) -> Option<Reminder> {
        self.fingered().map(|n| n.reminder)
    }

    /// Has the selected notes show their accidentals, or only where needed.
    pub fn set_reminder(&mut self, r: Reminder) {
        let notes = self.pitched();
        self.edit(|t| {
            for (l, g, p) in notes {
                t.set_reminder(l, g, p, r);
            }
        });
    }

    /// The first selected note that can have a finger and a string.
    pub fn fingered(&self) -> Option<Note> {
        let (l, g, p) = self.pitched().into_iter().next()?;
        let e = self.score().event(l)?;
        match g {
            None => e.all_notes().find(|n| n.pitch == p).copied(),
            Some(id) => e.grace(id)?.notes.iter().find(|n| n.pitch == p).copied(),
        }
    }

    /// Gives the selected notes this head, or a usual one if the first has it already.
    pub fn set_head(&mut self, head: Head) {
        let head = if self.fingered().is_some_and(|n| n.head == head) { Head::Normal } else { head };
        let notes = self.pitched();
        self.edit(|t| {
            for (l, g, p) in notes {
                t.set_head(l, g, p, head);
            }
        });
    }

    /// The selected notes of string players.
    fn stringed(&self) -> Vec<Loc> {
        let mut locs = self.sounding();
        locs.retain(|l| self.instrument(*l).has_harmonics());
        locs
    }

    /// Whether the selected notes are artificial harmonics, if they can be.
    pub fn harmonic(&self) -> Option<bool> {
        let locs = self.stringed();
        let is = |l: &Loc| self.score().event(*l).is_some_and(|e| e.notes.iter().any(|n| self.instrument(*l).harmonic(&e.notes, n.pitch).is_none()));
        (!locs.is_empty()).then(|| locs.iter().all(is))
    }

    /// Makes the selected notes artificial harmonics, touched a fourth above, or ordinary again.
    pub fn toggle_harmonic(&mut self) {
        let Some(is) = self.harmonic() else { return };
        let locs = self.stringed();
        let mut any = false;
        self.edit(|t| locs.into_iter().for_each(|l| any |= t.set_harmonic(l, !is)));
        if !any {
            self.notice = Some("An artificial harmonic is made of one note, not of a chord.".into());
        }
        self.repair();
    }

    /// Gives the selected notes a string, or takes it away if the first has it.
    pub fn set_string(&mut self, string: u8) {
        let string = Some(string).filter(|s| self.fingered().is_some_and(|n| n.string != Some(*s)));
        let notes = self.pitched();
        self.edit(|t| {
            for (l, g, p) in notes {
                t.set_string(l, g, p, string);
            }
        });
    }

    /// Gives the selected notes a finger. A single note that has it already loses it, and otherwise
    /// the next is selected, to go on with.
    pub fn set_finger(&mut self, finger: Option<Finger>) {
        let notes = self.pitched();
        let one = matches!(self.selection, Selection::Note(_)) && notes.len() == 1;
        let off = one && self.fingered().is_some_and(|n| n.finger == finger);
        self.edit(|t| {
            for (l, g, p) in &notes {
                t.set_finger(*l, *g, *p, finger.filter(|_| !off));
            }
        });
        if one && !off && finger.is_some() && !self.writing {
            self.select_after(notes[0]);
        }
    }

    /// Selects the note above another in its chord, or else the lowest of the next chord or grace.
    fn select_after(&mut self, (loc, grace, pitch): (Loc, Option<GraceId>, Pitch)) {
        let s = self.score();
        // Everything in an event in the order it is read.
        let all = |loc: Loc, e: &Event| -> Vec<Elem> {
            let graces = |after| e.graces(after).notes.iter().enumerate().flat_map(move |(index, g)| {
                g.pitches().map(move |p| Elem { loc, grace: Some(GraceId { after, index }), pitch: Some(p) })
            });
            let own = e.notes.iter().map(|n| Elem::new(loc, Some(n.pitch)));
            graces(false).chain(own).chain(graces(true)).collect()
        };
        let here = s.event(loc).map(|e| all(loc, e)).unwrap_or_default();
        let mut next = here.into_iter().skip_while(|e| (e.grace, e.pitch) != (grace, Some(pitch))).nth(1);
        let mut at = loc;
        while next.is_none()
            && let Some((l, e)) = s.next_event(at)
        {
            next = all(l, e).into_iter().next();
            at = l;
        }
        if let Some(e) = next {
            self.selection = Selection::Note(e);
        }
    }

    pub fn articulation(&mut self, a: Articulation) {
        if let Selection::Note(Elem { loc, grace: Some(id), .. }) = self.selection
            && a.fits_graces()
        {
            self.edit(|t| t.toggle_grace_articulation(loc, id, a));
            return;
        }
        let locs = self.events();
        // One press gives a mixed selection the mark everywhere; the next takes it off.
        // Rests can only wait, and are only meant where no notes are.
        let rests = a.is_fermata() && self.sounding().is_empty();
        let has = |s: &Score, l: Loc| s.event(l).is_none_or(|e| e.is_rest() && !rests || e.artics.contains(&a));
        let silent = if a.is_fermata() { self.silent_measures() } else { vec![] };
        let over = |s: &Score, (staff, m): (StaffId, usize)| s.staff_measure(staff, m).pause() == Some(a);
        let on = !locs.iter().all(|l| has(self.score(), *l)) || !silent.iter().all(|p| over(self.score(), *p));
        self.edit(|t| {
            for (staff, m) in silent {
                t.set_fermata(staff, m, on.then_some(a));
            }
            for l in locs {
                let now = t.score().event(l).is_some_and(|e| e.artics.contains(&a));
                let changes = if on { !has(t.score(), l) } else { now };
                if changes {
                    t.toggle_articulation(l, a);
                }
            }
        });
    }

    /// The selected notes, not rests, to put signs on.
    fn sounding(&self) -> Vec<Loc> {
        let mut locs = self.events();
        locs.retain(|l| self.score().event(*l).is_some_and(|e| !e.is_rest()));
        locs
    }

    /// Puts an ornament on every selected note; choosing the same again takes it off.
    pub fn ornament(&mut self, kind: OrnamentKind) {
        if let Selection::Note(Elem { loc, grace: Some(id), .. }) = self.selection {
            let now = self.score().event(loc).and_then(|e| e.grace(id)?.ornament);
            self.edit(|t| t.set_grace_ornament(loc, id, (now != Some(kind)).then_some(kind)));
            return;
        }
        let locs = self.sounding();
        let has = |s: &Score, l: Loc| s.event(l).and_then(|e| e.ornament).filter(|o| o.kind == kind);
        let on = !locs.iter().all(|l| has(self.score(), *l).is_some());
        self.edit(|t| {
            for l in locs {
                if on && has(t.score(), l).is_some() {
                    continue;
                }
                // Long trills usually have a line.
                let long = t.score().event(l).is_some_and(|e| e.dur.len() >= Frac::new(1, 2)) || t.score().held_to(l) != l;
                t.set_ornament(l, on.then(|| Ornament { line: long, ..Ornament::new(kind) }));
            }
        });
    }

    /// The kind of ornament on the first selected note that has one, or on a grace note selected by itself.
    pub fn ornament_shown(&self) -> Option<OrnamentKind> {
        match self.selection {
            Selection::Note(Elem { loc, grace: Some(id), .. }) => self.score().event(loc)?.grace(id)?.ornament,
            _ => self.selected_ornament().map(|o| o.kind),
        }
    }

    /// The ornament on the first selected note that has one, its accidentals as the player reads them.
    pub fn selected_ornament(&self) -> Option<Ornament> {
        if matches!(self.selection, Selection::Note(Elem { grace: Some(_), .. })) {
            return None;
        }
        let s = self.score();
        let (l, mut o) = self.events().into_iter().find_map(|l| Some((l, s.event(l)?.ornament?)))?;
        let (_, to_written) = s.written_key(l.staff.part, l.measure, self.view.concert);
        for above in [true, false] {
            let near = o.alter(above).and_then(|_| s.neighbour(l, above));
            o.set_alter(above, near.map(|p| p.transpose(to_written).alter));
        }
        Some(o)
    }

    pub fn ornament_line(&mut self, line: bool) {
        self.change_ornaments(|_, _, o| o.line = line);
    }

    /// Gives the note above or below an accidental, as read, or leaves it to the key.
    pub fn ornament_sign(&mut self, above: bool, alter: Option<i8>) {
        let concert = self.view.concert;
        self.change_ornaments(|s, l, o| {
            let (_, w) = s.written_key(l.staff.part, l.measure, concert);
            let top = s.event(l).and_then(Event::top).map(|p| p.transpose(w).diatonic());
            let step = if above { 1 } else { -1 };
            let near = top.zip(alter).map(|(top, a)| Pitch::from_diatonic(top + step, a).transpose(w.inverse()).alter);
            o.set_alter(above, near);
        });
    }

    fn change_ornaments(&mut self, f: impl Fn(&Score, Loc, &mut Ornament)) {
        let locs = self.events();
        self.edit(|t| {
            for l in locs {
                let Some(mut o) = t.score().event(l).and_then(|e| e.ornament) else { continue };
                f(t.score(), l, &mut o);
                t.set_ornament(l, Some(o));
            }
        });
    }

    /// Spreads every selected chord; choosing the same again takes the sign off.
    pub fn arpeggio(&mut self, a: Arpeggio) {
        let locs = self.sounding();
        let there = locs.iter().all(|l| self.score().event(*l).is_some_and(|e| e.arpeggio == Some(a)));
        self.edit(|t| locs.iter().for_each(|l| { t.set_arpeggio(*l, (!there).then_some(a)); }));
    }

    /// A line from the selected note to the next, or between all those selected.
    pub fn glissando(&mut self) {
        let mut locs = self.sounding();
        if locs.len() > 1 {
            let all = locs.clone();
            locs.retain(|l| self.score().next_event(*l).is_some_and(|n| all.contains(&n.0)));
        }
        let on = !locs.iter().all(|l| self.score().event(*l).is_some_and(|e| e.gliss));
        let done = self.edit(|t| locs.iter().filter(|l| t.set_gliss(**l, on)).count());
        if done == 0 {
            self.notice = Some("A glissando needs a pitched note right after this one.".into());
        }
    }

    /// The beats on which something can change during the one long note or rest that is selected.
    pub fn beats_within(&self) -> Vec<Frac> {
        let [loc] = self.events()[..] else { return vec![] };
        let s = self.score();
        let Some(e) = s.event(loc) else { return vec![] };
        let (time, late) = (s.measures[loc.measure].time, s.late(loc.measure));
        let next = |at: Frac| match time.group_at(late + at).filter(|_| time.unit >= 8) {
            Some((start, len)) => start + len - late,
            None => (late + at).floor_to(time.beat()) + time.beat() - late,
        };
        std::iter::successors(Some(next(loc.at)), |b| Some(next(*b))).take_while(|b| *b < loc.at + e.dur.len()).collect()
    }

    /// Puts a dynamic on the selected notes, or on a beat within the one selected. Where there are
    /// only rests, it stands under the first. A selected dynamic is changed or removed.
    pub fn dynamic(&mut self, d: Option<Dynamic>, within: Option<Frac>) {
        if let Some((id, _)) = self.selected_dynamic() {
            self.edit(|t| match d {
                Some(d) => t.set_direction(id, DirectionKind::Dynamic(d)),
                None => t.remove_direction(id),
            });
            return;
        }
        if let Selection::Dynamic(l) = self.selection {
            self.edit(|t| t.set_dynamic(l, d));
            return self.repair();
        }
        let under = |at: Loc| {
            let there = self.score().staff_measure(at.staff, at.measure).directions.iter();
            let index = there.clone().position(|o| o.at == at.at && matches!(o.kind, DirectionKind::Dynamic(_)));
            (at, index.map(|index| DirectionId { staff: at.staff, measure: at.measure, index }))
        };
        let rests: Vec<Loc> = self.events().into_iter().filter(|l| self.score().event(*l).is_none_or(Event::is_rest)).collect();
        let places: Vec<(Loc, Option<DirectionId>)> = match (within, self.events()[..].first()) {
            (Some(at), Some(l)) => vec![under(Loc { at, ..*l })],
            _ if rests.len() < self.events().len() => vec![],
            _ => self.stretches().into_iter().map(|(staff, (measure, at), _)| under(Loc { staff, measure, voice: 0, at })).collect(),
        };
        if !places.is_empty() {
            self.edit(|t| {
                for (l, old) in places {
                    match (d, old) {
                        (Some(d), _) => t.add_direction(l.staff, l.measure, Direction::new(l.at, DirectionKind::Dynamic(d))),
                        (None, Some(id)) => t.remove_direction(id),
                        (None, None) => {}
                    }
                }
            });
            return;
        }
        // On a block of measures, mark the first note of each voice.
        let mut seen = Vec::new();
        let mut locs = self.events();
        if d.is_some() {
            locs.retain(|l| {
                let voice = (l.staff, l.voice);
                let first = !seen.contains(&voice) && self.score().event(*l).is_some_and(|e| !e.is_rest());
                if first {
                    seen.push(voice);
                }
                first
            });
        }
        self.edit(|t| locs.iter().for_each(|l| { t.set_dynamic(*l, d); }));
    }

    pub fn tie(&mut self) {
        let notes = self.notes();
        if let [(loc, Some(id), pitch)] = notes[..] {
            if !self.edit(|t| t.toggle_grace_tie(loc, id, pitch)) {
                self.notice = Some("A tie needs the same note right after it.".into());
            }
            return;
        }
        self.edit(|t| notes.iter().filter(|n| n.1.is_none()).for_each(|(l, _, p)| { t.toggle_tie(*l, *p); }));
    }

    pub fn slur(&mut self) {
        if matches!(self.selection, Selection::Slur(_)) {
            return self.delete();
        }
        if matches!(self.selection, Selection::Note(Elem { grace: Some(_), .. })) {
            return self.change_graces(|g| g.slur = !g.slur);
        }
        if let Some((_, from, to)) = self.pair.filter(|p| p.0 == self.selection) {
            if !self.edit(|t| t.toggle_leap(from, to)) {
                self.notice = Some("A slur between voices needs one note after another, of the same player.".into());
            }
            return;
        }
        let (from, to) = match self.selection {
            Selection::Span { from, to } => (from, to),
            Selection::Note(e) => match self.score().next_event(e.loc) {
                Some((next, _)) => (e.loc, next),
                None => return,
            },
            _ => {
                self.notice = Some("Select a note, choose Extend, and then the note to slur it to.".into());
                return;
            }
        };
        if !self.edit(|t| t.toggle_slur(from, to)) {
            self.notice = Some("A slur needs a note at each end, and no more than two can lie over each other.".into());
        }
    }

    /// Points the stems of the selected notes, and of those under the same beams, the other way. Those
    /// turned by hand before go back to where the rules have them.
    pub fn flip(&mut self) {
        let width = self.layout.as_ref().map_or(0.0, |(k, _)| k.width);
        if let Selection::Slur(id) = self.selection {
            let now = self.layout(width).slurs().find(|s| s.0 == id).map(|(_, c, _)| {
                // Which side of the straight way between its ends.
                let down = across(c[0], c[3]);
                c[1..3].iter().map(|p| (p.x - c[0].x) * down.x + (p.y - c[0].y) * down.y).sum::<f32>() < 0.0
            });
            let Some(up) = now else { return };
            let chosen = self.score().slur_shape(id).way.is_some();
            return self.edit(|t| t.set_slur_way(id, (!chosen).then_some(Way::of(!up))));
        }
        let events = self.events();
        let layout = self.layout(width);
        let mut all: Vec<(Loc, bool)> = Vec::new();
        for l in events {
            let Some((up, mates)) = layout.stem(l) else { continue };
            all.extend(mates.into_iter().map(|l| (l, up)));
        }
        if all.is_empty() {
            self.notice = Some("Select notes with stems first.".into());
            return;
        }
        let chosen = all.iter().any(|(l, _)| self.score().event(*l).is_some_and(|e| e.set.stem.is_some()));
        self.edit(|t| all.iter().for_each(|(l, up)| t.set_stem(*l, (!chosen).then_some(Way::of(!up)))));
    }

    /// Whether the selection is in a part with more than one staff.
    pub fn can_cross(&self) -> bool {
        self.events().first().is_some_and(|l| self.score().parts[l.staff.part].own_staves() > 1)
    }

    /// Writes the selected notes so many staves lower, or higher, in the same voice and under the same
    /// beams.
    pub fn cross(&mut self, down: i8) {
        let s = self.score();
        let notes = self.events().into_iter().filter_map(|l| Some((l, s.event(l).filter(|e| !e.is_rest())?)));
        let all: Vec<(Loc, i8)> = notes.map(|(l, e)| (l, s.written_on(l.staff, e).staff as i8 - l.staff.staff as i8 + down)).collect();
        let several = self.can_cross();
        let mut moved = false;
        self.edit(|t| all.iter().for_each(|(l, by)| moved |= t.set_cross(*l, *by)));
        if !moved {
            self.notice = Some(match (all.is_empty(), several) {
                (true, _) => "Select notes first.".into(),
                (_, false) => "This instrument has only one staff.".into(),
                _ => format!("There is no staff {} in this part.", if down > 0 { "below" } else { "above" }),
            });
        }
    }

    /// Beams each selected note with the one before it or not. Several together begin a new beam.
    pub fn beam(&mut self, how: Beaming) {
        let events: Vec<Loc> = self.events().into_iter().filter(|l| self.score().event(*l).is_some_and(|e| !e.is_rest())).collect();
        let mut before: Option<Loc> = None;
        let several = events.len() > 1;
        let mut all = Vec::new();
        for l in events {
            let first = before.is_none_or(|b| (b.staff, b.voice, b.measure) != (l.staff, l.voice, l.measure));
            all.push((l, if first && several && how == Beaming::Together { Beaming::Apart } else { how }));
            before = Some(l);
        }
        self.edit(|t| all.iter().for_each(|(l, b)| t.set_beaming(*l, *b)));
    }

    /// The slurs that start or end on selected notes, or else those that go over them.
    pub fn slurs_here(&self) -> Vec<SlurId> {
        if let Selection::Slur(id) = self.selection {
            return vec![id];
        }
        let events = self.events();
        let (Some(first), Some(last)) = (events.first(), events.last()) else { return vec![] };
        let s = self.score();
        let mut all: Vec<(SlurId, Loc, Loc)> = Vec::new();
        let mut lines: Vec<(StaffId, usize)> = events.iter().map(|l| (l.staff, l.voice)).collect();
        lines.dedup();
        for (staff, voice) in lines {
            let loc = |(measure, at): (usize, Frac)| Loc { staff, voice, measure, at };
            all.extend(s.slurs(staff, voice, false).into_iter().map(|(a, b)| (SlurId::Slur(loc(a)), loc(a), loc(b))));
            all.extend(s.slurs(staff, voice, true).into_iter().map(|(a, b)| (SlurId::Phrase(loc(a)), loc(a), loc(b))));
        }
        for part in first.staff.part..=last.staff.part {
            all.extend(s.leaps(part).into_iter().map(|(a, b)| (SlurId::Leap(a, b), a, b)));
        }
        let at_end: Vec<SlurId> = all.iter().filter(|a| events.contains(&a.1) || events.contains(&a.2)).map(|a| a.0).collect();
        if !at_end.is_empty() {
            return at_end;
        }
        let time = |l: &Loc| (l.measure, l.at);
        let over = |a: &&(SlurId, Loc, Loc)| {
            events.iter().any(|l| (l.staff, l.voice) == (a.1.staff, a.1.voice) && time(&a.1) <= time(l) && time(l) <= time(&a.2))
        };
        all.iter().filter(over).map(|a| a.0).collect()
    }

    /// Puts the slurs at the selected notes over or under them, or where the rules have it.
    pub fn slur_side(&mut self, way: Option<Way>) {
        let all = self.slurs_here();
        self.edit(|t| all.iter().for_each(|id| t.set_slur_way(*id, way)));
    }

    /// From the start of what is selected to its end, on any staff.
    pub fn time_selected(&self) -> Option<((usize, Frac), (usize, Frac))> {
        let all = self.stretches();
        Some((all.iter().map(|s| s.1).min()?, all.iter().map(|s| s.2).max()?))
    }

    /// By staff, the time from the first selected note to the end of the last. Staves with no
    /// notes are left out, unless that leaves nothing.
    fn stretches(&self) -> Vec<Stretch> {
        let s = self.score();
        let mut out: Vec<Stretch> = Vec::new();
        let mark = if let Selection::Dynamic(l) = self.selection { Some(l) } else { None };
        for l in self.events().into_iter().chain(mark) {
            let Some(e) = s.event(l).filter(|e| !e.is_rest()) else { continue };
            let (from, to) = ((l.measure, l.at), (l.measure, l.at + e.dur.len()));
            match out.iter_mut().find(|x| x.0 == l.staff) {
                Some(x) => (x.1, x.2) = (x.1.min(from), x.2.max(to)),
                None => out.push((l.staff, from, to)),
            }
        }
        if let (true, Some((staves, ms))) = (out.is_empty() && self.has_selection(), self.block()) {
            let (from, to) = match (self.selection, self.events()[..].last()) {
                // Rests were chosen: keep to them.
                (Selection::Note(_) | Selection::Span { .. }, Some(l)) => {
                    let first = self.events()[0];
                    let len = s.event(*l).map_or(Frac::ZERO, |e| e.dur.len());
                    ((first.measure, first.at), (l.measure, l.at + len))
                }
                _ => ((ms.start, Frac::ZERO), (ms.end - 1, s.measures[ms.end - 1].len())),
            };
            out.extend(staves.into_iter().map(|staff| (staff, from, to)));
        }
        out
    }

    /// Puts a hairpin under the selection, or takes away the one that is there. A selected
    /// hairpin changes shape.
    pub fn hairpin(&mut self, shape: Hairpin) {
        self.line(|len| DirectionKind::Hairpin { words: None, shape, len }, false);
    }

    /// Likewise with words and dashes in place of the wedge. If the words are there without dashes and
    /// selected, they get some up to the end of the measure.
    pub fn gradual(&mut self, words: &str, shape: Hairpin) {
        let kind = |len| DirectionKind::Hairpin { words: Some(words.into()), shape, len };
        if let Selection::Direction(id) = self.selection
            && let Some(at) = self.score().direction(id).filter(|d| matches!(d.kind, DirectionKind::Expression(_))).map(|d| d.at)
        {
            let len = self.score().measures[id.measure].len() - at;
            self.edit(|t| {
                t.remove_direction(id);
                t.add_direction(id.staff, id.measure, Direction::new(at, kind(len)));
            });
            self.selection = Selection::None;
            return;
        }
        self.line(kind, false);
    }

    /// Writes the selection so many octaves lower than it sounds, under a line that says so, or
    /// takes that line away. A selected octave line changes.
    pub fn octave_line(&mut self, octaves: i8) {
        self.line(|len| DirectionKind::Octave { octaves, len }, false);
    }

    /// Holds the pedal down through the selection, or takes away the mark that is there.
    pub fn pedal(&mut self) {
        self.line(|len| DirectionKind::Pedal { len }, true);
    }

    /// What the octave line that is selected says, or the one over the first selected note.
    pub fn octave_selected(&self) -> Option<i8> {
        if let Selection::Direction(id) = self.selection {
            return match self.score().direction(id)?.kind {
                DirectionKind::Octave { octaves, .. } => Some(octaves),
                _ => None,
            };
        }
        let first = *self.events().first()?;
        Some(self.score().octave_on(first.staff, first.measure, first.at)).filter(|o| *o != 0)
    }

    /// Puts a line of some kind at the selection, or takes away the one that is there. One `for_part`
    /// goes on the last staff of each part, for all of them.
    fn line(&mut self, kind: impl Fn(Frac) -> DirectionKind, for_part: bool) {
        if let Selection::Direction(id) = self.selection {
            let Some(old) = self.score().direction(id).map(|d| d.kind.clone()) else { return };
            if let Some(new) = old.len().map(&kind).filter(|k| k.is_like(&old)) {
                if new == old {
                    self.edit(|t| t.remove_direction(id));
                } else {
                    self.edit(|t| t.set_direction(id, new));
                }
            }
            return;
        }
        let mut stretches = self.stretches();
        if for_part {
            for s in &mut stretches {
                s.0.staff = self.score().parts[s.0.part].staves.len() - 1;
            }
            stretches.sort_by_key(|s| (s.0.part, s.1));
            stretches.dedup_by(|b, a| {
                let same = a.0 == b.0;
                a.2 = if same { a.2.max(b.2) } else { a.2 };
                same
            });
        }
        let new: Vec<(StaffId, usize, Direction)> = stretches
            .into_iter()
            .map(|(staff, from, to)| {
                let len = self.score().between(from, to);
                (staff, from.0, Direction::new(from.1, kind(len)))
            })
            .collect();
        let place = |s: &Score, (staff, measure, d): &(StaffId, usize, Direction)| {
            let index = s.staff_measure(*staff, *measure).directions.iter().position(|x| x.is_same(d))?;
            Some(DirectionId { staff: *staff, measure: *measure, index })
        };
        let there = new.iter().all(|n| place(self.score(), n).is_some());
        self.edit(|t| {
            for n in new {
                match place(t.score(), &n) {
                    Some(id) if there => t.remove_direction(id),
                    Some(_) => {}
                    None => t.add_direction(n.0, n.1, n.2),
                }
            }
        });
    }

    /// The words of the selected line, if it has some.
    pub fn line_words(&self) -> Option<&str> {
        let Selection::Direction(id) = self.selection else { return None };
        if let DirectionKind::Hairpin { words, .. } = &self.score().direction(id)?.kind { words.as_deref() } else { None }
    }

    /// Changes the words of the selected line, which may turn it the other way.
    pub fn set_line_words(&mut self, text: String) {
        let Selection::Direction(id) = self.selection else { return };
        if let Some(DirectionKind::Hairpin { shape, len, words: Some(_) }) = self.score().direction(id).map(|d| d.kind.clone()) {
            let shape = Hairpin::said(&text).unwrap_or(shape);
            self.edit(|t| t.set_direction(id, DirectionKind::Hairpin { shape, len, words: Some(text) }));
        }
    }

    /// Writes words at the start of the selection, or in place of the selected ones.
    pub fn words(&mut self, kind: DirectionKind) {
        if let Selection::Direction(id) = self.selection
            && self.selected_words().is_some()
        {
            self.edit(|t| t.set_direction(id, kind));
            // Changing between technique and expression can change its place among the marks.
            self.selection = Selection::None;
            return;
        }
        let places = self.stretches();
        self.edit(|t| {
            for (staff, (measure, at), _) in places {
                t.add_direction(staff, measure, Direction::new(at, kind.clone()));
            }
        });
    }

    /// Whether what is selected about loudness is over the staff, for the upper voices alone. There
    /// is nothing to choose where everything goes above.
    pub fn side_selected(&self) -> Option<bool> {
        let s = self.score();
        match self.selection {
            Selection::Direction(id) => s.direction(id).filter(|d| d.kind.is_loudness() && !s.is_sung(id.staff)).map(|d| d.above),
            Selection::Note(Elem { loc, grace: None, .. }) | Selection::Dynamic(loc) => {
                let plain = s.event(loc)?.dynamic.is_some_and(|d| !d.passes());
                (plain && is_upper(loc.voice) && !s.is_sung(loc.staff)).then(|| s.dynamic_is_above(loc, &s.ends_above(loc.staff)))
            }
            _ => None,
        }
    }

    /// Moves it to the other side.
    pub fn change_side(&mut self) {
        let Some(above) = self.side_selected() else { return };
        match self.selection {
            Selection::Direction(id) => {
                let Some(new) = self.score().direction(id).map(|d| Direction { above: !above, moved: Moved::default(), ..d.clone() }) else { return };
                self.edit(|t| t.set_above(id, !above));
                self.select_mark(id.staff, id.measure, &new);
            }
            Selection::Note(Elem { loc, .. }) | Selection::Dynamic(loc) if !above => {
                // Set apart from its note, which is for all.
                let Some(d) = self.score().event(loc).and_then(|e| e.dynamic) else { return };
                let new = Direction { above: true, ..Direction::new(loc.at, DirectionKind::Dynamic(d)) };
                self.edit(|t| {
                    t.set_dynamic(loc, None);
                    t.add_direction(loc.staff, loc.measure, new.clone());
                });
                self.select_mark(loc.staff, loc.measure, &new);
            }
            _ => self.notice = Some("It goes with a hairpin over the staff, or another voice has its own here.".into()),
        }
    }

    fn select_mark(&mut self, staff: StaffId, measure: usize, d: &Direction) {
        let index = self.score().staff_measure(staff, measure).directions.iter().position(|o| o.is_same(d));
        self.selection = index.map_or(Selection::None, |index| Selection::Direction(DirectionId { staff, measure, index }));
    }

    pub fn selected_dynamic(&self) -> Option<(DirectionId, Dynamic)> {
        let Selection::Direction(id) = self.selection else { return None };
        match self.score().direction(id)?.kind {
            DirectionKind::Dynamic(d) => Some((id, d)),
            _ => None,
        }
    }

    /// Where a chord symbol would go: at the start of the selection, on its top staff, or where the
    /// selected one is.
    pub fn chord_place(&self) -> Option<Spot> {
        if let Selection::Direction(id) = self.selection
            && let Some(Direction { at, kind: DirectionKind::Chord(_), .. }) = self.score().direction(id)
        {
            return Some((id.staff, id.measure, *at));
        }
        let (staff, (measure, at), _) = self.stretches().into_iter().next()?;
        Some((staff, measure, at))
    }

    /// From what sounds to what the player of a staff reads.
    fn as_read(&self, (staff, measure, _): Spot) -> Interval {
        self.score().written_key(staff.part, measure, self.view.concert).1
    }

    /// The chord symbol somewhere as it is read, or nothing.
    pub fn chord_at(&self, spot: Spot) -> String {
        let (staff, measure, at) = spot;
        let mut there = self.score().staff_measure(staff, measure).directions.iter().filter(|d| d.at == at);
        let h = there.find_map(|d| if let DirectionKind::Chord(h) = &d.kind { Some(h) } else { None });
        h.map_or(String::new(), |h| h.transpose(self.as_read(spot)).to_string())
    }

    /// Writes a chord symbol as it is read, or removes the one there if the text is empty.
    pub fn set_chord(&mut self, spot: Spot, text: &str) {
        let (staff, measure, at) = spot;
        if text.trim() == self.chord_at(spot) {
            return;
        }
        let new = text.parse::<Harmony>().map(|h| h.transpose(self.as_read(spot).inverse()));
        if new.is_err() && !text.trim().is_empty() {
            return;
        }
        let mut there = self.score().staff_measure(staff, measure).directions.iter();
        let old = there.position(|d| d.at == at && matches!(d.kind, DirectionKind::Chord(_)));
        self.edit(|t| {
            if let Some(index) = old {
                t.remove_direction(DirectionId { staff, measure, index });
            }
            if let Ok(h) = new {
                t.add_direction(staff, measure, Direction::new(at, DirectionKind::Chord(h)));
            }
        });
        if matches!(self.selection, Selection::Direction(_)) {
            self.selection = Selection::None;
        }
    }

    /// The next place a note or rest starts on the same staff, in any voice, which it selects.
    pub fn chord_after(&mut self, (staff, measure, at): Spot) -> Option<Spot> {
        let s = self.score();
        let next = (measure..s.measures.len()).find_map(|m| {
            let starts = (0..VOICES).flat_map(|voice| with_onsets(s.voice(staff, m, voice)).map(move |(at, _)| Loc { staff, measure: m, voice, at }));
            // An empty measure has one place, its start.
            let empty = s.staff_measure(staff, m).is_silent().then_some(Loc { staff, measure: m, voice: 0, at: Frac::ZERO });
            starts.chain(empty).filter(|l| (m, l.at) > (measure, at)).min_by_key(|l| (l.at, l.voice))
        })?;
        self.selection = match s.event(next) {
            Some(e) => Selection::Note(Elem::new(next, e.notes.last().map(|n| n.pitch))),
            None => Selection::None,
        };
        Some((staff, next.measure, next.at))
    }

    /// The selected words, if that is what is selected.
    pub fn selected_words(&self) -> Option<&DirectionKind> {
        let Selection::Direction(id) = self.selection else { return None };
        self.score().direction(id).map(|d| &d.kind).filter(|k| matches!(k, DirectionKind::Technique(_) | DirectionKind::Expression(_)))
    }

    /// Puts strokes on every selected note; pressing the same again takes them off.
    pub fn tremolo(&mut self, strokes: u8) {
        let mut locs = self.events();
        locs.retain(|l| self.score().event(*l).is_some_and(|e| !e.is_rest()));
        let there = locs.iter().all(|l| self.score().event(*l).is_some_and(|e| e.tremolo == strokes));
        let strokes = if there { 0 } else { strokes };
        self.edit(|t| locs.iter().for_each(|l| { t.set_tremolo(*l, strokes); }));
    }

    /// Alternates the selected note with the next, or parts two that alternate already.
    pub fn tremolo_between(&mut self) {
        let Some(loc) = self.events().first().copied() else { return };
        let Some(e) = self.score().event(loc) else { return };
        let strokes = if e.tremolo == 0 { 3 } else { e.tremolo };
        let done = if e.alternate.is_empty() {
            self.edit(|t| t.join_tremolo(loc, strokes))
        } else {
            self.edit(|t| t.part_tremolo(loc))
        };
        if !done {
            self.notice = Some("This needs two different notes of the same length, side by side in one measure.".into());
        } else if let Some(p) = self.score().event(loc).and_then(|e| e.notes.last()).map(|n| n.pitch) {
            self.selection = Selection::Note(Elem::new(loc, Some(p)));
        }
    }

    /// What copying would take, how to say it, and for notes where it ends.
    fn taken(&self) -> Option<(Copied, String, Option<Loc>)> {
        let count = |n: usize, w: &str| if n == 1 { format!("1 {w}") } else { format!("{n} {w}s") };
        let run = |a, b| {
            let (x, end) = self.score().excerpt(a, b)?;
            let said = match x.count() {
                1 if self.score().event(a).is_some_and(|e| !e.is_rest() && e.notes.len() > 1) => count(1, "chord"),
                n => count(n, "note"),
            };
            Some((Copied::Notes(x), said, Some(end)))
        };
        match self.selection {
            Selection::Note(Elem { loc, grace: None, .. }) => run(loc, loc),
            Selection::Span { from, to } => run(from, to),
            Selection::Direction(id) => Some((Copied::Notes(Excerpt::mark(self.score().direction(id)?)), "1 mark".into(), None)),
            Selection::Dynamic(l) => Some((Copied::Dynamic(self.score().event(l)?.dynamic?), "1 dynamic".into(), None)),
            Selection::Measures { .. } => {
                let (staves, measures) = self.block()?;
                let on = if staves.len() == 1 { "1 staff".into() } else { format!("{} staves", staves.len()) };
                let said = format!("{} on {on}", count(measures.len(), "measure"));
                Some((Copied::Measures(self.score().copy(&staves, measures)), said, None))
            }
            _ => None,
        }
    }

    /// Whether anything was copied.
    pub fn copy(&mut self) -> bool {
        let Some((clip, said, _)) = self.taken() else {
            if self.has_selection() {
                self.notice = Some("Select notes, marks or measures to copy.".into());
            }
            return false;
        };
        self.clip = Some(clip);
        self.notice = Some(format!("Copied {said}."));
        true
    }

    /// Copies, and leaves silence.
    pub fn cut(&mut self) {
        if !self.copy() {
            return;
        }
        // The chord that was copied goes, not only the note of it that is selected.
        if let Selection::Note(Elem { loc, .. }) = self.selection {
            self.edit(|t| t.delete(loc));
            self.selection = Selection::Note(Elem::new(loc, None));
            self.repair();
        } else {
            self.delete();
        }
    }
    pub fn can_paste(&self) -> bool {
        self.clip.is_some()
    }

    /// Where to paste: on each of these staves, from there on.
    fn paste_places(&self) -> Vec<Loc> {
        let voice = self.cursor.voice;
        match self.selection {
            Selection::None if self.writing => vec![self.cursor],
            Selection::Note(Elem { loc, .. }) | Selection::Dynamic(loc) => vec![loc],
            Selection::Span { from, to } => vec![if (to.measure, to.at) < (from.measure, from.at) { to } else { from }],
            Selection::Direction(id) => {
                let at = self.score().direction(id).map_or(Frac::ZERO, |d| d.at);
                vec![Loc { staff: id.staff, measure: id.measure, voice, at }]
            }
            _ => {
                let Some((staves, measures)) = self.block() else { return vec![] };
                staves.into_iter().map(|staff| Loc { staff, measure: measures.start, voice, at: Frac::ZERO }).collect()
            }
        }
    }

    pub fn paste(&mut self) {
        if let Some(clip) = self.clip.clone() {
            self.paste_at(&clip, self.paste_places());
        }
    }

    /// The parts with measures selected that can be divided there, each with the first staff selected.
    pub fn can_divide(&self) -> Vec<StaffId> {
        let Some((staves, measures)) = self.block().filter(|_| !self.is_condensed()) else { return vec![] };
        let s = self.score();
        let mut out: Vec<StaffId> = staves.into_iter().filter(|id| s.parts[id.part].divides() && measures.clone().all(|m| s.is_there(*id, m))).collect();
        out.dedup_by_key(|id| id.part);
        out
    }

    /// Gives half of the players a staff of their own for the selected measures.
    pub fn divide(&mut self) {
        let Some((_, measures)) = self.block() else { return };
        let ids = self.can_divide();
        let new: Vec<StaffId> = self.edit(|t| ids.iter().filter_map(|id| t.divide(*id, measures.clone())).collect());
        match (ids.first(), new.last()) {
            (Some(first), Some(last)) => self.selection = Selection::Measures { from: (*first, measures.start), to: (*last, measures.end - 1) },
            _ => self.notice = Some(format!("A part can have up to {} staves.", score::MOST_STAVES)),
        }
        self.repair();
    }

    /// The staves and measures that are selected, or those of the note that is.
    fn here(&self) -> (Vec<StaffId>, std::ops::Range<usize>) {
        self.block().unwrap_or_else(|| {
            let (staff, measures) = self.cue_place();
            (vec![staff], measures)
        })
    }

    /// Whether the selected measures could repeat so many before them.
    pub fn can_repeat(&self, n: usize) -> bool {
        let (_, measures) = self.here();
        !self.is_condensed() && measures.len().is_multiple_of(n) && measures.start >= n
    }

    /// Whether any of the selected measures repeat what was before.
    pub fn has_repeats(&self) -> bool {
        let (staves, measures) = self.here();
        staves.iter().any(|s| measures.clone().any(|m| self.score().repeats(*s, m).is_some()))
    }

    /// Puts signs in the selected measures to play again those before them.
    pub fn repeat_before(&mut self, n: u8) {
        let (staves, measures) = self.here();
        if self.is_condensed() || !self.edit(|t| t.repeat_before(&staves, measures.clone(), n)) {
            self.notice = Some("There has to be a measure of the same length before it.".into());
            return;
        }
        if let (Some(first), Some(last)) = (staves.first(), staves.last()) {
            self.selection = Selection::Measures { from: (*first, measures.start), to: (*last, measures.end - 1) };
        }
        self.repair();
    }

    /// Writes the notes in place of such signs.
    pub fn write_out(&mut self) {
        let (staves, measures) = self.here();
        self.edit(|t| t.write_out(&staves, measures));
        self.repair();
    }

    /// The parts that are divided in the selected measures.
    pub fn can_unite(&self) -> Vec<usize> {
        let Some((staves, measures)) = self.block().filter(|_| !self.is_condensed()) else { return vec![] };
        let s = self.score();
        let mut parts: Vec<usize> = staves.iter().map(|id| id.part).collect();
        parts.dedup();
        let divided = |part: usize| (1..s.parts[part].staves.len()).any(|staff| measures.clone().any(|m| s.is_there(StaffId { part, staff }, m)));
        parts.retain(|p| s.parts[*p].divides() && divided(*p));
        parts
    }

    /// Writes what is selected again in notes twice as long, or half.
    pub fn stretch(&mut self, twice: bool) {
        let s = self.score();
        let (jobs, whole) = match self.selection {
            Selection::Note(Elem { loc, grace: None, .. }) => (s.time_of(loc, loc).map(|t| vec![(loc.staff, vec![loc.voice], t)]), false),
            Selection::Span { from, to } => (s.time_of(from, to).map(|t| vec![(from.staff, vec![from.voice], t)]), false),
            Selection::Measures { .. } => {
                let time = |ms: std::ops::Range<usize>| ((ms.start, Frac::ZERO), (ms.end - 1, s.measures[ms.end - 1].len()));
                (self.block().map(|(staves, ms)| staves.into_iter().map(|id| (id, (0..VOICES).collect(), time(ms.clone()))).collect()), true)
            }
            _ => (None, false),
        };
        let Some(jobs) = jobs.filter(|_| !self.is_condensed()) else {
            self.notice = Some("Select notes or measures first.".into());
            return;
        };
        let done = self.doc.attempt(|t| jobs.iter().map(|(id, voices, time)| t.stretch(*id, voices, *time, twice)).collect::<Option<Vec<_>>>());
        let Some(done) = done else {
            self.notice = Some("Some of them can't be written so: a tuplet can't go across a barline, and there are no longer or shorter notes than there are.".into());
            return;
        };
        let last = done.iter().flatten().map(|d| d.1.measure).max();
        match (whole, self.selection, done.iter().flatten().next()) {
            (true, Selection::Measures { from, to }, _) => {
                let (a, b) = (from.1.min(to.1), from.1.max(to.1));
                let b = if twice { last.unwrap_or(b).max(a) } else { b };
                self.selection = Selection::Measures { from: (from.0, a), to: (to.0, b) };
            }
            (_, Selection::Span { .. }, Some((from, to))) if from != to => self.selection = Selection::Span { from: *from, to: *to },
            _ => {}
        }
        self.repair();
    }

    /// Puts them back on one staff there, in chords or voices.
    pub fn unite(&mut self) {
        let Some((_, measures)) = self.block() else { return };
        let parts = self.can_unite();
        let (Some(first), Some(last)) = (parts.first().copied(), parts.last().copied()) else { return };
        let lost: usize = self.edit(|t| parts.iter().filter_map(|p| t.unite(*p, measures.clone())).sum());
        if lost > 0 {
            self.notice = Some("Some lines were left out, as a staff has no more than four voices.".into());
        }
        let at = |part, m| (StaffId { part, staff: 0 }, m);
        self.selection = Selection::Measures { from: at(first, measures.start), to: at(last, measures.end - 1) };
        self.repair();
    }

    /// Whether whole measures were copied, and there are staves selected to share them out among.
    pub fn can_share_out(&self) -> bool {
        matches!((&self.clip, &self.selection), (Some(Copied::Measures(_)), Selection::Measures { .. }))
    }

    /// Pastes with a share for each staff selected: chords go to several players, and several lines
    /// onto fewer staves.
    pub fn share_out(&mut self) {
        let (Some(Copied::Measures(clip)), Some((staves, measures))) = (self.clip.clone(), self.block()) else { return };
        let (Some(first), Some(last)) = (staves.first().copied(), staves.last().copied()) else { return };
        if staves.iter().any(|s| self.score().parts[s.part].at(measures.start).is_kit()) {
            self.notice = Some("Nothing pasted: percussion without pitch can't have a share.".into());
            return;
        }
        let (shares, lost) = clip.arranged(staves.len());
        let done = self.doc.attempt(|t| {
            let written: usize = staves.iter().zip(&shares).map(|(s, c)| t.paste(c, *s, measures.start)).sum();
            (written > 0).then_some(())
        });
        self.notice = match done {
            None => Some("Nothing pasted: those measures have a different length.".into()),
            Some(()) if lost > 0 => Some("Some lines were left out, as a staff has no more than four voices.".into()),
            Some(()) => None,
        };
        if done.is_some() {
            self.selection = Selection::Measures { from: (first, measures.start), to: (last, measures.start + clip.measures() - 1) };
        }
        self.repair();
    }

    /// Writes what is selected once more, right after itself.
    pub fn repeat(&mut self) {
        let Some((clip, _, end)) = self.taken() else { return };
        let places = match (&clip, end, self.block()) {
            (Copied::Notes(_), Some(end), _) => vec![end],
            (Copied::Measures(_), _, Some((staves, measures))) => {
                vec![Loc { staff: staves[0], measure: measures.end, voice: self.cursor.voice, at: Frac::ZERO }]
            }
            _ => return,
        };
        self.paste_at(&clip, places);
    }

    fn paste_at(&mut self, clip: &Copied, places: Vec<Loc>) {
        let (Some(first), Some(last)) = (places.first().copied(), places.last().copied()) else { return };
        let shown = self.view.staves(self.score());
        match clip {
            Copied::Notes(x) => {
                let done = self.doc.attempt(|t| places.iter().map(|l| t.paste_excerpt(*l, x)).collect::<Option<Vec<_>>>());
                let Some(done) = done else {
                    self.notice = Some("Nothing pasted: a tuplet can't go across a barline, or start inside another.".into());
                    return;
                };
                if let Some((_, last)) = done.first().filter(|_| self.writing) {
                    let len = self.score().event(*last).map_or(Frac::ZERO, |e| e.dur.len());
                    self.cursor = self.after(*last, len);
                    self.stay_on_staff();
                }
                self.selection = match done[..] {
                    [(from, to)] if x.count() > 1 => Selection::Span { from, to },
                    [(loc, _)] if x.count() == 1 => {
                        let top = self.score().event(loc).and_then(|e| e.notes.last()).map(|n| n.pitch);
                        Selection::Note(Elem::new(loc, top))
                    }
                    _ => self.selection,
                };
            }
            Copied::Dynamic(d) => {
                let on = |t: &mut Tx, l: Loc| {
                    if !t.set_dynamic(l, Some(*d)) {
                        let kind = DirectionKind::Dynamic(*d);
                        t.add_direction(l.staff, l.measure, Direction { at: l.at, kind, above: false, moved: Moved::default() });
                    }
                };
                self.doc.edit(|t| places.iter().for_each(|l| on(t, *l)));
            }
            Copied::Measures(c) => {
                // One staff goes to every staff selected, and several from the first on.
                let tops = if c.staves() == 1 { &places[..] } else { &places[..1] };
                let done = self.doc.attempt(|t| Some(tops.iter().map(|l| t.paste(c, l.staff, l.measure)).sum::<usize>()).filter(|n| *n > 0));
                if done.is_none() {
                    self.notice = Some("Nothing pasted: those measures have a different length.".into());
                    return;
                }
                let last = if c.staves() == 1 {
                    last.staff
                } else {
                    let row = shown.iter().position(|s| *s == first.staff).unwrap_or(0);
                    shown.get(row + c.staves() - 1).or(shown.last()).copied().unwrap_or(first.staff)
                };
                self.selection = Selection::Measures { from: (first.staff, first.measure), to: (last, first.measure + c.measures() - 1) };
            }
        }
        self.repair();
    }

    /// The measure that measure-level commands act on.
    pub fn current_measure(&self) -> usize {
        self.block().map_or(self.cursor.measure, |b| b.1.start)
    }

    /// Where a new clef goes: before the next note while writing, else before the selected one, else
    /// at the start of the measure.
    pub fn clef_place(&self) -> (StaffId, usize, Frac) {
        let c = self.cursor;
        match self.selection {
            _ if self.writing => {
                let over = c.at >= self.score().measures[c.measure].len();
                let next = over && c.measure + 1 < self.score().measures.len();
                if over { (c.staff, c.measure + next as usize, Frac::ZERO) } else { (c.staff, c.measure, c.at) }
            }
            Selection::Note(Elem { loc, .. }) => (loc.staff, loc.measure, loc.at),
            Selection::Span { from, to } => {
                let first = if (to.measure, to.at) < (from.measure, from.at) { to } else { from };
                (first.staff, first.measure, first.at)
            }
            _ => (c.staff, self.current_measure(), Frac::ZERO),
        }
    }
}

const BESIDE_A_NOTE: &str = "A grace note goes beside a note that is already there.";

/// Puts a new grace among others, written as they are. One alone before a note is an eighth with
/// a stroke; a second makes them both sixteenths without.
fn add_grace(g: &mut Graces, id: GraceId, pitch: Pitch) {
    let (single, several) = (Dur::new(Base::Eighth), Dur::new(Base::N16));
    if g.notes.is_empty() {
        g.slash = !id.after;
    } else if g.notes.len() == 1 && g.slash && g.notes[0].dur == single {
        g.slash = false;
        g.notes[0].dur = several;
    }
    let index = id.index.min(g.notes.len());
    let beside = index.checked_sub(1).or((!g.notes.is_empty()).then_some(0));
    let dur = beside.map_or(if id.after { several } else { single }, |i| g.notes[i].dur);
    g.notes.insert(index, Grace::new(dur, [pitch]));
}

/// Pages sized for the music, or as asked for.
fn sheets(engraver: &mut Engraver, doc: &Document, view: &View) -> Sheets {
    let score = doc.score();
    let pages = score.pages(view.part());
    let (w, h) = pages.size(view.staves(score).len());
    let margin = 14.0;
    let tall = engraver.layout(doc, view, Flow::Continuous).size().y + 14.0;
    let fits = (h - 2.0 * margin) / tall;
    // A staff is four spaces tall. Never so large that a system runs off the page.
    let space_mm = pages.staff.map_or(fits.clamp(0.6, 1.75), |s| (s / 4.0).min(fits.max(0.6)));
    let k = 1.0 / space_mm;
    let layout = engraver.layout(doc, view, Flow::Pages { width: w * k, height: h * k, margin: margin * k });
    let name = view.part().map_or("Score".into(), |p| score.parts[p].instrument.name.clone());
    Sheets { name, layout, space_mm }
}

/// The condensed score on its paper, and the score that this is a layout of.
fn condensed(score: &Score, concert: bool) -> (Document, Sheets) {
    let shared = score.condensed(&[], &[]);
    let doc = Document::new(shared.score);
    let hidden = |p: &usize| shared.shared.iter().any(|s| *p == s.at + 1 || *p == s.at + 2);
    let view = View { parts: (0..doc.score().parts.len()).filter(|p| !hidden(p)).collect(), concert };
    let mut engraver = Engraver::default();
    let first = sheets(&mut engraver, &doc, &view);
    let (w, h) = score.pages(None).size(view.parts.len());
    let mut space_mm = first.space_mm;
    loop {
        let k = 1.0 / space_mm;
        let margin = 14.0 * k;
        let (doc, layout) = engraver.condensed(score, concert, Flow::Pages { width: w * k, height: h * k, margin });
        // Where players are apart there are more staves, which must fit too.
        let fits = (h * k - 2.0 * margin) / layout.tallest();
        if fits >= 1.0 || space_mm <= 0.6 {
            return (doc, Sheets { name: "Condensed score".into(), layout, space_mm });
        }
        space_mm = (space_mm * fits * 0.98).max(0.6);
    }
}

fn key_pitch(s: &Score, staff: StaffId, measure: usize, key: u8, concert: bool) -> Option<Pitch> {
    let instrument = s.parts[staff.part].at(measure);
    if instrument.is_kit() {
        return instrument.kit.iter().find(|d| d.key == key).map(|d| d.at);
    }
    let (signature, to_written) = s.written_key(staff.part, measure, concert);
    Some(Pitch::from_midi(key.into(), signature).transpose(to_written.inverse()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_symbols_are_written_as_they_are_read() {
        let i = ["clarinet-bb", "violin"].map(|i| instrument(i).unwrap()).to_vec();
        let mut e = Editor::new(Score::new("", i, 2, TimeSig::new(4, 4), Key::new(0)));
        let loc = |q| Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::new(q, 4) };
        let c: Pitch = "C5".parse().unwrap();
        e.edit(|t| [0, 2].map(|q| t.enter(loc(q), Dur::new(Base::Half), &[c])));
        e.select(Elem::new(loc(0), Some(c)), false);
        let first = e.chord_place().unwrap();
        e.set_chord(first, "f#m7/C#");
        assert_eq!(e.chord_at(first), "F#m7/C#");
        // A clarinet sounds a tone lower.
        let marks = |e: &Editor| e.score().staff_measure(staff(0), 0).directions.iter().map(|d| d.kind.clone()).collect::<Vec<_>>();
        assert_eq!(marks(&e), [DirectionKind::Chord("Em7/B".parse().unwrap())]);
        e.view.concert = true;
        assert_eq!(e.chord_at(first), "Em7/B");
        let second = e.chord_after(first).unwrap();
        assert_eq!((second.1, second.2), (0, Frac::new(1, 2)));
        let third = e.chord_after(second).unwrap();
        assert_eq!((third.1, third.2), (1, Frac::ZERO));
        assert_eq!(e.chord_after(third), None);
        // What is no chord changes nothing, and an empty text removes it.
        e.set_chord(first, "?");
        assert_eq!(e.chord_at(first), "Em7/B");
        e.set_chord(first, " ");
        assert_eq!(marks(&e), []);
    }

    #[test]
    fn a_condensed_score_is_read_on_pages_and_left_as_it_was_found() {
        let mut e = Editor::new(score::demo());
        let before = e.doc.version();
        assert_eq!(e.paper, Paper::Scroll);
        e.show_condensed();
        assert_eq!((e.is_condensed(), e.paper), (true, Paper::Pages));
        let (layout, shown) = e.laid_out(1000.0);
        let pairs = shown.parts.iter().filter(|p| p.instrument.name.ends_with("1.2")).count();
        let lines = layout.staves().iter().filter(|s| layout.shows(**s, 0)).count();
        assert!(pairs > 0);
        assert_eq!(lines + pairs, View::full(e.score(), false).staves(e.score()).len(), "two on one staff");
        assert!(e.pdf().starts_with(b"%PDF"));
        // To a part and back, where everything is as it was.
        e.show_part(Some(0));
        assert_eq!((e.is_condensed(), e.paper, e.view.parts.len()), (false, Paper::Scroll, 1));
        e.show_part(None);
        assert_eq!(e.laid_out(1000.0).1.parts.len(), e.score().parts.len());
        assert_eq!(e.doc.version(), before);
    }

    fn editor() -> Editor {
        let i = ["violin", "clarinet-bb", "harp"].iter().filter_map(|i| instrument(i)).collect();
        Editor::new(Score::new("", i, 2, TimeSig::new(4, 4), Key::new(0)))
    }
    fn staff(part: usize) -> StaffId {
        StaffId { part, staff: 0 }
    }
    fn pitches(e: &Editor, part: usize, measure: usize) -> Vec<String> {
        let v = e.score().voice(staff(part), measure, e.cursor.voice);
        v.iter().map(|e| e.notes.iter().map(|n| n.pitch.to_string()).collect::<Vec<_>>().join("+")).collect()
    }

    fn enter(e: &mut Editor, part: usize, steps: &[Step]) {
        e.selection = Selection::None;
        e.cursor = Loc { staff: staff(part), measure: 0, voice: 0, at: Frac::ZERO };
        e.start_writing();
        steps.iter().for_each(|s| e.type_step(*s));
        e.stop_writing();
    }
    fn directions(e: &Editor, part: usize, measure: usize) -> &[Direction] {
        &e.score().staff_measure(staff(part), measure).directions
    }
    fn select_measures(e: &mut Editor, a: (usize, usize), b: (usize, usize)) {
        e.selection = Selection::Measures { from: (staff(a.0), a.1), to: (staff(b.0), b.1) };
    }

    #[test]
    fn a_hairpin_covers_the_notes_of_every_selected_staff_that_plays() {
        let mut e = editor();
        e.set_base(Base::Quarter);
        enter(&mut e, 0, &[Step::C, Step::D, Step::E]);
        select_measures(&mut e, (0, 0), (2, 1));
        e.hairpin(Hairpin::Crescendo);
        let pin = |shape| Direction::new(Frac::ZERO, DirectionKind::Hairpin { words: None, shape, len: Frac::new(3, 4) });
        assert_eq!(directions(&e, 0, 0), [pin(Hairpin::Crescendo)]);
        assert!(directions(&e, 1, 0).is_empty() && directions(&e, 2, 0).is_empty());
        // The other shape takes its place, and the same again removes it.
        e.hairpin(Hairpin::Diminuendo);
        assert_eq!(directions(&e, 0, 0), [pin(Hairpin::Diminuendo)]);
        e.hairpin(Hairpin::Diminuendo);
        assert!(directions(&e, 0, 0).is_empty());
    }

    #[test]
    fn a_line_can_be_pulled_by_its_ends() {
        let mut e = editor();
        e.set_base(Base::Quarter);
        enter(&mut e, 0, &[Step::C; 12]);
        let pin = |shape, len| DirectionKind::Hairpin { words: None, shape, len };
        e.edit(|t| {
            t.add_direction(staff(0), 0, Direction::new(Frac::new(1, 4), pin(Hairpin::Crescendo, Frac::new(1, 2))));
            t.add_direction(staff(0), 2, Direction::new(Frac::ZERO, pin(Hairpin::Diminuendo, Frac::new(1, 2))));
        });
        e.selection = Selection::Direction(DirectionId { staff: staff(0), measure: 0, index: 0 });
        let first = e.line_selected();
        assert!(e.pull_line_to(true, (1, Frac::new(1, 2)), false));
        assert_eq!(e.line_selected().unwrap().1, [(0, Frac::new(1, 4)), (1, Frac::new(1, 2))]);
        // The next one is in the way, and stays.
        assert!(e.pull_line_to(true, (2, Frac::new(1, 4)), true));
        assert_eq!(e.line_selected().unwrap().1[1], (1, Frac::ONE));
        assert_eq!(directions(&e, 0, 2).len(), 1);
        // Its start goes into another measure, and it stays selected.
        assert!(e.pull_line_to(false, (1, Frac::ZERO), true));
        assert_eq!(e.line_selected().unwrap().1, [(1, Frac::ZERO), (1, Frac::ONE)]);
        assert!(!e.pull_line_to(false, (1, Frac::ONE), true), "nothing would be left");
        assert!(directions(&e, 0, 0).is_empty());
        // All of that is one step.
        e.undo();
        e.selection = Selection::Direction(DirectionId { staff: staff(0), measure: 0, index: 0 });
        assert_eq!(e.line_selected(), first);
    }

    #[test]
    fn a_cresc_gets_dashes_and_turns_into_a_hairpin_and_back() {
        let mut e = editor();
        e.set_base(Base::Quarter);
        enter(&mut e, 0, &[Step::C, Step::D, Step::E]);
        select_measures(&mut e, (0, 0), (0, 0));
        e.words(DirectionKind::Expression("cresc.".into()));
        let id = DirectionId { staff: staff(0), measure: 0, index: 0 };
        let line = |w: Option<&str>, shape| DirectionKind::Hairpin { words: w.map(Into::into), shape, len: Frac::ONE };
        let at = |e: &mut Editor, f: &dyn Fn(&mut Editor)| {
            e.selection = Selection::Direction(id);
            f(e);
            directions(e, 0, 0).iter().map(|d| d.kind.clone()).collect::<Vec<_>>()
        };
        assert_eq!(at(&mut e, &|e| e.gradual("cresc.", Hairpin::Crescendo)), [line(Some("cresc."), Hairpin::Crescendo)]);
        assert_eq!(at(&mut e, &|e| e.set_line_words("poco dim.".into())), [line(Some("poco dim."), Hairpin::Diminuendo)]);
        assert_eq!(at(&mut e, &|e| e.hairpin(Hairpin::Crescendo)), [line(None, Hairpin::Crescendo)]);
        assert_eq!(at(&mut e, &|e| e.gradual("cresc.", Hairpin::Crescendo)), [line(Some("cresc."), Hairpin::Crescendo)]);
        assert_eq!(at(&mut e, &|e| e.gradual("cresc.", Hairpin::Crescendo)), []);
    }

    #[test]
    fn dynamics_go_on_later_beats_and_rests_and_can_be_changed() {
        let mut e = editor();
        e.set_base(Base::Half);
        enter(&mut e, 0, &[Step::C]);
        let start = Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::ZERO };
        let beat = |n| Frac::new(n, 4);
        let at = |n, d| Direction::new(beat(n), DirectionKind::Dynamic(d));
        e.selection = Selection::Span { from: start, to: start };
        assert_eq!(e.beats_within(), [beat(1)]);
        e.dynamic(Some(Dynamic::F), None);
        e.dynamic(Some(Dynamic::P), Some(beat(1)));
        assert_eq!(e.score().event(start).unwrap().dynamic, Some(Dynamic::F));
        assert_eq!(directions(&e, 0, 0), [at(1, Dynamic::P)]);
        // On the rest after it.
        let rest = Loc { at: beat(2), ..start };
        e.selection = Selection::Span { from: rest, to: rest };
        e.dynamic(Some(Dynamic::Pp), None);
        assert_eq!(directions(&e, 0, 0), [at(1, Dynamic::P), at(2, Dynamic::Pp)]);
        e.dynamic(None, None);
        assert_eq!(directions(&e, 0, 0), [at(1, Dynamic::P)]);
        // Changed and removed when it is what is selected.
        e.selection = Selection::Direction(DirectionId { staff: staff(0), measure: 0, index: 0 });
        assert!(e.has_selection());
        e.dynamic(Some(Dynamic::Mf), None);
        assert_eq!(directions(&e, 0, 0), [at(1, Dynamic::Mf)]);
        e.dynamic(None, None);
        assert!(directions(&e, 0, 0).is_empty());
        e.undo();
        assert_eq!(directions(&e, 0, 0), [at(1, Dynamic::Mf)]);
    }

    #[test]
    fn words_go_on_each_staff_and_can_be_changed_and_deleted() {
        let mut e = editor();
        enter(&mut e, 0, &[Step::C]);
        enter(&mut e, 1, &[Step::C]);
        select_measures(&mut e, (0, 0), (1, 0));
        e.words(DirectionKind::Technique("con sord.".into()));
        assert_eq!((directions(&e, 0, 0).len(), directions(&e, 1, 0).len()), (1, 1));
        let id = DirectionId { staff: staff(1), measure: 0, index: 0 };
        e.selection = Selection::Direction(id);
        e.words(DirectionKind::Expression("dolce".into()));
        assert_eq!(directions(&e, 1, 0)[0].kind, DirectionKind::Expression("dolce".into()));
        e.selection = Selection::Direction(id);
        e.delete();
        assert!(directions(&e, 1, 0).is_empty());
        assert_eq!((directions(&e, 0, 0).len(), e.selection), (1, Selection::None));
        e.undo();
        assert_eq!(directions(&e, 1, 0).len(), 1);
    }

    #[test]
    fn marks_can_be_put_on_silence() {
        let mut e = editor();
        select_measures(&mut e, (0, 1), (0, 1));
        e.words(DirectionKind::Technique("tacet".into()));
        e.hairpin(Hairpin::Crescendo);
        assert_eq!(directions(&e, 0, 1).len(), 2);
        e.score().check().unwrap();
    }

    #[test]
    fn both_sides_of_a_tremolo_can_be_edited() {
        let mut e = editor();
        enter(&mut e, 0, &[Step::C, Step::E]);
        let loc = Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::ZERO };
        e.selection = Selection::Note(Elem::new(loc, Some("C5".parse().unwrap())));
        e.tremolo_between();
        assert_eq!(e.notice, None);
        e.selection = Selection::Note(Elem::new(loc, Some("E5".parse().unwrap())));
        e.step(1);
        let shown = |e: &Editor| e.score().event(loc).unwrap().all_notes().map(|n| n.pitch.to_string()).collect::<Vec<_>>();
        assert_eq!(shown(&e), ["C5", "F5"]);
        assert_eq!(e.selection, Selection::Note(Elem::new(loc, Some("F5".parse().unwrap()))));
        // Deleting one side leaves a plain tremolo on the other.
        e.delete();
        assert_eq!(shown(&e), ["C5"]);
        assert_eq!(e.score().event(loc).unwrap().tremolo, 3);
        e.score().check().unwrap();
        e.undo();
        e.selection = Selection::Note(Elem::new(loc, Some("C5".parse().unwrap())));
        e.tremolo_between();
        assert_eq!(pitches(&e, 0, 0)[..2], ["C5", "F5"]);
    }

    /// The graces before and after the note in the first measure at a count of quarters.
    fn graces(e: &Editor, quarters: i64) -> (Vec<String>, Vec<String>) {
        let ev = e.score().event(Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::new(quarters, 4) }).unwrap();
        let show = |g: &Graces| {
            let one = |n: &Grace| format!("{} {}", n.pitches().map(|p| p.to_string()).collect::<Vec<_>>().join("+"), n.dur);
            g.notes.iter().map(one).collect()
        };
        (show(&ev.before), show(&ev.after))
    }

    #[test]
    fn typed_graces_go_with_the_note_just_written() {
        let mut e = editor();
        e.start_writing();
        e.toggle_grace();
        assert!(e.notice.take().is_some(), "there is no note yet");
        e.type_step(Step::D);
        assert!(e.notice.take().is_some() && !e.doc.can_undo());
        e.toggle_grace();
        e.type_step(Step::C);
        e.toggle_grace();
        e.type_step(Step::D);
        let slash = |e: &Editor| e.selected_graces().is_some_and(|g| g.2.slash);
        assert_eq!((graces(&e, 0).0, slash(&e)), (vec!["D5 1/8".to_string()], true));
        e.type_step(Step::B);
        assert_eq!((graces(&e, 0).0, slash(&e)), (vec!["D5 1/16".into(), "B4 1/16".into()], false));
        e.set_base(Base::N32);
        e.chord = true;
        e.type_step(Step::G);
        assert_eq!(graces(&e, 0).0, ["D5 1/32", "G4+B4 1/32"]);
        // The melody goes on where it was, at its own speed.
        (e.chord, e.grace) = (false, false);
        e.type_step(Step::E);
        assert_eq!(pitches(&e, 0, 0)[..2], ["C5", "E4"]);
        assert_eq!(e.dur, Dur::new(Base::Quarter));
        e.score().check().unwrap();
    }

    #[test]
    fn a_selected_grace_is_edited_by_itself() {
        let mut e = editor();
        enter(&mut e, 0, &[Step::C, Step::G]);
        let loc = Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::new(1, 4) };
        e.selection = Selection::Note(Elem::new(loc, Some("G4".parse().unwrap())));
        e.add_grace(false);
        e.add_grace(false);
        e.selection = Selection::Note(Elem::new(loc, Some("G4".parse().unwrap())));
        e.add_grace(true);
        assert_eq!(graces(&e, 1), (vec!["A4 1/16".into(), "B4 1/16".into()], vec!["A4 1/16".into()]));
        e.step(2);
        assert_eq!(graces(&e, 1).1, ["C5 1/16"]);
        assert_eq!(pitches(&e, 0, 0)[1], "G4");
        // Back through them all with the arrow key, to the note before.
        let walk: Vec<String> = (0..4).map(|_| { e.select_beside(-1); let Selection::Note(x) = e.selection else { panic!() }; x.pitch.unwrap().to_string() }).collect();
        assert_eq!(walk, ["G4", "B4", "A4", "C5"]);
        e.select_beside(1);
        e.slur();
        assert!(e.selected_graces().unwrap().2.slur);
        e.set_base(Base::Eighth);
        assert_eq!(graces(&e, 1).0, ["A4 1/8", "B4 1/8"]);
        assert_eq!(e.score().event(loc).unwrap().dur, Dur::new(Base::Quarter));
        e.delete();
        assert_eq!(graces(&e, 1).0, ["B4 1/8"]);
        e.delete();
        assert_eq!((graces(&e, 1).0.len(), e.selection), (0, Selection::Note(Elem::new(loc, Some("G4".parse().unwrap())))));
        // Moving a whole measure takes the ones left with it.
        e.select_measure(staff(0), 0, false);
        e.octave(1);
        assert_eq!(graces(&e, 1).1, ["C6 1/16"]);
    }

    #[test]
    fn a_touch_puts_a_grace_before_the_next_note_or_after_the_last() {
        let mut e = editor();
        enter(&mut e, 0, &[Step::C, Step::D]);
        e.start_writing();
        e.toggle_grace();
        let x = |e: &mut Editor, quarters: i64| e.layout(80.0).x_of(0, Frac::new(quarters, 4)).unwrap();
        let (c, d, rest) = (x(&mut e, 0), x(&mut e, 1), x(&mut e, 2));
        let find = |e: &mut Editor, x: f32| {
            let g = e.grace_place(80.0, staff(0), 0, x)?.0;
            Some(((g.loc.at / Frac::new(1, 4)).num(), g.id.after, g.id.index, g.onto))
        };
        assert_eq!(find(&mut e, c - 1.0), Some((0, false, 0, false)));
        assert_eq!(find(&mut e, (c + d) / 2.0), Some((1, false, 0, false)));
        assert_eq!(find(&mut e, (d + rest) / 2.0), Some((1, true, 0, false)));
        let written = "E5".parse().unwrap();
        let place = e.grace_place(80.0, staff(0), 0, d - 1.0).unwrap().0;
        e.write_grace(place, written);
        // Now one can go on either side of it, or in its place.
        let Selection::Note(g) = e.selection else { panic!() };
        let gx = e.layout(80.0).position(g).unwrap().x;
        assert_eq!(find(&mut e, gx), Some((1, false, 0, true)));
        assert_eq!(find(&mut e, gx - 1.0), Some((1, false, 0, false)));
        assert_eq!(find(&mut e, gx + 0.8), Some((1, false, 1, false)));
        // An empty measure has no note for one to belong to.
        assert!(e.grace_place(80.0, staff(0), 1, rest + 40.0).is_none());
    }

    #[test]
    fn typing_letters_follows_the_melody() {
        let mut e = editor();
        e.start_writing();
        for s in [Step::C, Step::E, Step::G, Step::C, Step::B] {
            e.type_step(s);
        }
        assert_eq!(pitches(&e, 0, 0), ["C5", "E5", "G5", "C6"]);
        assert_eq!(e.score().voice(staff(0), 1, 0)[0].notes[0].pitch.to_string(), "B5");
    }

    #[test]
    fn typing_past_the_end_grows_the_score() {
        let mut e = editor();
        e.start_writing();
        e.set_base(Base::Whole);
        (0..3).for_each(|_| e.type_step(Step::A));
        assert_eq!(e.score().measures.len(), 3);
        e.score().check().unwrap();
    }

    #[test]
    fn a_clarinettist_types_what_they_read() {
        let mut e = editor();
        e.cursor.staff = staff(1);
        e.start_writing();
        // C major sounding is D major to them, so F means F sharp, which sounds E.
        e.type_step(Step::D);
        e.type_step(Step::F);
        assert_eq!(pitches(&e, 1, 0)[..2], ["C5", "E5"]);
        e.view.concert = true;
        e.type_step(Step::F);
        assert_eq!(pitches(&e, 1, 0)[2], "F5");
    }

    #[test]
    fn chords_stack_on_the_note_just_written() {
        let mut e = editor();
        e.start_writing();
        e.type_step(Step::C);
        e.chord = true;
        e.type_step(Step::E);
        e.type_step(Step::G);
        assert_eq!(pitches(&e, 0, 0)[0], "C5+E5+G5");
    }

    #[test]
    fn keys_held_together_make_a_chord_and_others_follow() {
        let mut e = editor();
        let heard = |e: &mut Editor| e.sounded.take().map_or(0, |s| s.1.len());
        e.key_down(60);
        e.key_down(64);
        assert_eq!(heard(&mut e), 2, "played without writing, keys are only heard");
        e.keys_up();
        assert!(!e.doc.can_undo());
        e.start_writing();
        for k in [60, 67, 64] {
            e.key_down(k);
        }
        e.key_up(64);
        e.key_down(64);
        assert_eq!(heard(&mut e), 3, "a key struck again is heard but doesn't leave the chord");
        [60, 64, 67].iter().for_each(|k| e.key_up(*k));
        e.key_down(62);
        e.key_up(62);
        e.key_down(64);
        assert!(!e.chord);
        assert_eq!(pitches(&e, 0, 0), ["C4+E4+G4", "D4", "E4", ""]);
    }

    #[test]
    fn keys_of_a_drum_pad_write_the_sound_they_stand_for() {
        let mut e = editor();
        e.edit(|t| t.add_player(instrument("percussion").unwrap()));
        let part = e.score().parts.iter().position(|p| p.instrument.is_kit()).unwrap();
        e.cursor = Loc { staff: staff(part), measure: 0, voice: 0, at: Frac::ZERO };
        e.start_writing();
        e.cursor = Loc { staff: staff(part), ..e.cursor };
        e.key_down(38);
        e.keys_up();
        let written = e.score().event(Loc { at: Frac::ZERO, ..e.cursor }).unwrap().notes[0].pitch;
        assert_eq!(e.score().parts[part].instrument.drum(written).unwrap().key, 38);
        let before = e.doc.version();
        e.key_down(127);
        assert!(e.notice.is_some() && e.doc.version() == before);
    }

    #[test]
    fn what_is_written_moved_or_selected_can_be_heard() {
        let mut e = editor();
        let heard = |e: &mut Editor| e.sounded.take().map(|(l, p)| (l.at, p.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(" ")));
        let some = |n, d, p: &str| Some((Frac::new(n, d), p.to_string()));
        e.start_writing();
        e.type_step(Step::C);
        let first = heard(&mut e).unwrap().1;
        e.chord = true;
        e.type_step(Step::E);
        let chord = heard(&mut e).unwrap().1;
        assert!(chord.starts_with(&first) && chord.contains(' '), "{chord}");
        e.chord = false;
        e.type_rest();
        e.stop_writing();
        assert_eq!(heard(&mut e), None);
        let loc = Loc { at: Frac::ZERO, measure: 0, ..e.cursor };
        let low = e.score().event(loc).unwrap().notes[0].pitch;
        e.select(Elem::new(loc, Some(low)), false);
        assert_eq!(heard(&mut e), some(0, 1, &first));
        e.octave(1);
        assert_eq!(heard(&mut e), some(0, 1, &Pitch { octave: low.octave + 1, ..low }.to_string()));
        e.undo();
        e.select_measure(loc.staff, 0, false);
        assert_eq!(heard(&mut e), None);
        e.octave(1);
        assert!(heard(&mut e).unwrap().1.contains(' '), "the first chord of those moved");
    }

    #[test]
    fn a_fermata_goes_over_rests_that_are_chosen_themselves() {
        let mut e = Editor::new(Score::new("", vec![instrument("violin").unwrap(), instrument("viola").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
        let staff = |part| StaffId { part, staff: 0 };
        let at = |n: i64| Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::new(n, 4) };
        e.edit(|t| t.enter(at(0), Dur::new(Base::Half), &[Pitch::new(Step::A, 0, 4)]));
        let signs = |e: &Editor| {
            let s = e.score();
            let over = |l| s.event(l).unwrap().artics.len();
            ([over(at(0)), over(at(2))], [(0, 1), (1, 0), (1, 1)].map(|(p, m)| s.staff_measure(staff(p), m).fermata.is_some()))
        };
        e.selection = Selection::Note(Elem::new(at(2), None));
        e.articulation(Articulation::Accent);
        assert_eq!(signs(&e), ([0, 0], [false; 3]));
        e.articulation(Articulation::Fermata);
        assert_eq!(signs(&e), ([0, 1], [false; 3]));
        e.articulation(Articulation::Fermata);
        // Everybody waits: on the note, or on the silence.
        e.selection = Selection::Measures { from: (staff(0), 0), to: (staff(1), 0) };
        e.articulation(Articulation::Fermata);
        assert_eq!(signs(&e), ([1, 0], [false, true, false]));
        e.articulation(Articulation::Fermata);
        assert_eq!(signs(&e), ([0, 0], [false; 3]));
    }

    #[test]
    fn what_is_said_of_a_grace_note_is_not_said_of_its_note() {
        let mut e = Editor::new(Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
        let at = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
        let (low, high) = (Pitch::new(Step::A, 0, 4), Pitch::new(Step::C, 0, 5));
        e.edit(|t| {
            t.enter(at, Dur::new(Base::Quarter), &[high]);
            t.set_graces(at, false, |g| g.notes = vec![Grace::new(Dur::new(Base::Eighth), [low])])
        });
        let grace = Elem { loc: at, grace: Some(GraceId { after: false, index: 0 }), pitch: Some(low) };
        e.selection = Selection::Note(grace);
        e.articulation(Articulation::Accent);
        e.set_reminder(Reminder::Bracketed);
        assert_eq!(e.reminder(), Some(Reminder::Bracketed));
        // On to the note itself, once it has a finger.
        e.set_finger(Finger::new(2));
        assert_eq!(e.selection, Selection::Note(Elem::new(at, Some(high))));
        let event = e.score().event(at).unwrap();
        assert_eq!((event.before.notes[0].artics.len(), event.before.notes[0].notes[0].finger), (1, Finger::new(2)));
        assert_eq!((event.artics.len(), event.notes[0]), (0, Note::new(high)));
        // A fermata is for the note.
        e.selection = Selection::Note(grace);
        e.articulation(Articulation::Fermata);
        assert_eq!(e.score().event(at).unwrap().artics, [Articulation::Fermata]);
    }

    #[test]
    fn notes_go_to_the_other_staff_and_back() {
        let harp = vec![instrument("harp").unwrap(), instrument("violin").unwrap()];
        let mut e = Editor::new(Score::new("", harp, 1, TimeSig::new(4, 4), Key::new(0)));
        let at = |n| Loc { staff: StaffId { part: 0, staff: 1 }, measure: 0, voice: 0, at: Frac::new(n, 8) };
        for n in 0..4 {
            e.edit(|t| t.enter(at(n), Dur::new(Base::Eighth), &[Pitch::new(Step::C, 0, 4)]));
        }
        e.selection = Selection::Span { from: at(2), to: at(3) };
        let ways = |e: &Editor| (0..4).map(|n| e.score().event(at(n)).unwrap().set.cross).collect::<Vec<_>>();
        e.cross(1);
        assert!(e.notice.take().is_some() && ways(&e) == [0; 4], "there is no staff below");
        e.cross(-1);
        assert_eq!((e.notice.take(), ways(&e)), (None, vec![0, 0, -1, -1]));
        assert_eq!(e.layout(0.0).stem(at(0)).unwrap().1.len(), 4);
        e.cross(1);
        assert_eq!(ways(&e), [0; 4]);
        let violin = Loc { staff: StaffId { part: 1, staff: 0 }, ..at(0) };
        e.edit(|t| t.enter(violin, Dur::new(Base::Eighth), &[Pitch::new(Step::C, 0, 5)]));
        e.selection = Selection::Note(Elem::new(violin, None));
        assert!(!e.can_cross());
        e.cross(-1);
        assert!(e.notice.is_some());
    }

    #[test]
    fn stems_flip_and_flip_back_with_all_under_their_beam() {
        let mut e = Editor::new(Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
        let at = |n| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(n, 8) };
        for n in 0..4 {
            e.edit(|t| t.enter(at(n), Dur::new(Base::Eighth), &[Pitch::new(Step::A, 0, 4)]));
        }
        let ups = |e: &mut Editor| (0..4).map(|n| e.layout(0.0).stem(at(n)).unwrap().0).collect::<Vec<_>>();
        assert_eq!(ups(&mut e), [true; 4]);
        e.selection = Selection::Note(Elem::new(at(1), None));
        e.flip();
        assert_eq!(ups(&mut e), [false; 4]);
        // Any of them turns them all back.
        e.selection = Selection::Note(Elem::new(at(3), None));
        e.flip();
        assert_eq!(ups(&mut e), [true; 4]);
        e.selection = Selection::Span { from: at(1), to: at(2) };
        e.beam(Beaming::Together);
        let beam = |e: &mut Editor, n| e.layout(0.0).stem(at(n)).unwrap().1.len();
        assert_eq!([0, 1, 2, 3].map(|n| beam(&mut e, n)), [1, 3, 3, 3]);
        e.slur();
        e.selection = Selection::Note(Elem::new(at(2), None));
        assert_eq!(e.slurs_here(), [SlurId::Slur(at(1))]);
        e.slur_side(Some(Way::Up));
        assert_eq!(e.score().slur_shape(SlurId::Slur(at(1))).way, Some(Way::Up));

        // Or by itself.
        e.selection = Selection::Slur(SlurId::Slur(at(1)));
        let over = |e: &mut Editor| {
            let (_, c, _) = e.layout(0.0).slurs().next().unwrap();
            c[1].y < c[0].y
        };
        assert!(over(&mut e));
        e.flip();
        assert!(!over(&mut e), "back under the stems, which are up");
        e.flip();
        assert!(over(&mut e));
        let height = |e: &mut Editor| e.layout(0.0).slurs().next().unwrap().1.map(|p| p.y);
        let before = height(&mut e);
        assert!(e.nudge(0, 10) && e.is_moved());
        assert!(before.iter().zip(height(&mut e)).all(|(a, b)| (a - b - 1.0).abs() < 1e-3));
        e.put_back();
        assert!(!e.is_moved() && height(&mut e) == before);
        e.delete();
        assert_eq!((e.layout(0.0).slurs().count(), e.selection), (0, Selection::None));
    }

    #[test]
    fn a_slur_joins_two_notes_chosen_on_two_staves() {
        let mut e = Editor::new(Score::new("", vec![instrument("piano").unwrap(), instrument("violin").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
        let at = |part, staff, q| Loc { staff: StaffId { part, staff }, measure: 0, voice: 0, at: Frac::new(q, 4) };
        let c = |octave| Pitch::new(Step::C, 0, octave);
        for (l, p) in [(at(0, 1, 0), c(3)), (at(0, 0, 2), c(5)), (at(1, 0, 3), c(5))] {
            e.edit(|t| t.enter(l, Dur::new(Base::Quarter), &[p]));
        }
        let choose = |e: &mut Editor, a: Loc, b: Loc| {
            e.selection = Selection::None;
            e.select(Elem::new(a, None), false);
            e.select(Elem::new(b, None), true);
            e.slur();
        };
        // In either order, and again to take it off.
        choose(&mut e, at(0, 0, 2), at(0, 1, 0));
        assert_eq!(e.score().leaps(0), [(at(0, 1, 0), at(0, 0, 2))]);
        e.slur();
        assert_eq!(e.score().leaps(0), []);
        // Not to another player.
        choose(&mut e, at(0, 0, 2), at(1, 0, 3));
        assert_eq!(e.score().leaps(0), []);
        assert!(e.notice.is_some());
    }

    #[test]
    fn an_accidental_applies_to_one_note_and_then_the_bar_remembers() {
        let mut e = editor();
        e.start_writing();
        e.accidental(1);
        e.type_step(Step::F);
        assert_eq!(e.accidental, None);
        e.type_step(Step::F);
        assert_eq!(pitches(&e, 0, 0)[..2], ["F#4", "F#4"]);
    }

    #[test]
    fn stepping_and_marking_a_selection_is_one_undo_each() {
        let mut e = editor();
        e.start_writing();
        for s in [Step::C, Step::D, Step::E, Step::F] {
            e.type_step(s);
        }
        e.stop_writing();
        e.select_measure(staff(0), 0, false);
        e.step(1);
        e.articulation(Articulation::Accent);
        assert_eq!(pitches(&e, 0, 0), ["D5", "E5", "F5", "G5"]);
        assert!(e.score().voice(staff(0), 0, 0).iter().all(|e| e.artics.len() == 1));
        e.undo();
        e.undo();
        assert_eq!(pitches(&e, 0, 0), ["C5", "D5", "E5", "F5"]);
    }

    #[test]
    fn a_selection_is_transposed_by_an_interval_and_respelled() {
        let mut e = editor();
        e.start_writing();
        for s in [Step::C, Step::D, Step::E, Step::F] {
            e.type_step(s);
        }
        e.stop_writing();
        e.select_measure(staff(0), 0, false);
        e.transpose(Interval::new(2, 4));
        assert_eq!(pitches(&e, 0, 0), ["E5", "F#5", "G#5", "A5"]);
        e.respell();
        assert_eq!(pitches(&e, 0, 0), ["E5", "Gb5", "Ab5", "A5"]);
        e.respell();
        assert_eq!(pitches(&e, 0, 0), ["E5", "F#5", "G#5", "A5"]);
    }

    #[test]
    fn transposing_a_selection_keeps_its_ties_and_chords() {
        let mut e = editor();
        e.start_writing();
        e.set_base(Base::Half);
        e.toggle_dot();
        e.type_step(Step::C);
        e.type_step(Step::D);
        e.stop_writing();
        e.select_all();
        e.step(1);
        assert_eq!(pitches(&e, 0, 0), ["D5", "E5"]);
        assert_eq!(pitches(&e, 0, 1)[0], "E5");
        assert!(e.score().voice(staff(0), 0, 0)[1].notes[0].tie);
    }

    #[test]
    fn removing_the_viewed_part_falls_back_to_the_score() {
        let mut e = editor();
        e.show_part(Some(2));
        e.select_measure(staff(2), 0, false);
        e.edit(|t| t.remove_part(2));
        assert_eq!(e.view.parts, [0, 1]);
        assert_eq!(e.selection, Selection::None);
        assert!(e.score().parts.get(e.cursor.staff.part).is_some());
    }

    #[test]
    fn pitches_stay_within_what_a_file_can_hold() {
        let mut e = editor();
        e.start_writing();
        e.type_step(Step::B);
        e.stop_writing();
        e.select_all();
        for by in [1, -1] {
            (0..20).for_each(|_| e.octave(by));
            (0..20).for_each(|_| e.step(by * 7));
            (0..150).for_each(|_| e.semitone(by));
            assert_eq!(from_json(&to_json(e.score())).as_ref().ok(), Some(e.score()));
        }
    }

    #[test]
    fn undoing_everything_leaves_a_usable_editor() {
        let mut e = editor();
        e.start_writing();
        e.set_base(Base::Half);
        for i in 0..20 {
            e.type_step(Step::ALL[i % 7]);
        }
        while e.doc.can_undo() {
            e.undo();
            e.layout(80.0);
        }
        e.type_step(Step::C);
        e.score().check().unwrap();
    }

    #[test]
    fn percussion_is_written_by_place_letter_or_name() {
        let i = ["percussion", "violin"].iter().filter_map(|i| instrument(i)).collect();
        let mut e = Editor::new(Score::new("", i, 2, TimeSig::new(4, 4), Key::new(3)));
        e.start_writing();
        e.set_base(Base::Quarter);
        assert!(e.on_kit());
        // Letters find the drum with that name, nearest the last. There is no G below the staff.
        e.accidental(1);
        e.type_step(Step::F);
        e.type_step(Step::C);
        e.type_step(Step::B);
        e.type_drum("C#5".parse().unwrap());
        let kit = e.score().parts[0].instrument.clone();
        let got = pitches(&e, 0, 0);
        assert!(got.iter().all(|p| kit.drum(p.parse().unwrap()).is_some()), "{got:?}");
        assert_eq!((&got[0][..1], &got[1][..], &got[3][..]), ("F", "C5", "C#5"));
        // Of two in one place, a tap gives the one last used.
        assert_eq!(e.written_at(e.cursor, None, "C5".parse::<Pitch>().unwrap().diatonic()).to_string(), "C#5");
        // Piano keys mean nothing here.
        e.type_key(60);
        assert_eq!(pitches(&e, 0, 1), Vec::<String>::new());
        e.stop_writing();
        // Arrows go from sound to sound and stop at the ends.
        e.selection = Selection::Note(Elem::new(Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::ZERO }, Some(got[0].parse().unwrap())));
        (0..20).for_each(|_| e.step(-1));
        assert_eq!(pitches(&e, 0, 0)[0], "D4");
        (0..20).for_each(|_| e.semitone(1));
        e.octave(1);
        e.accidental(-1);
        assert_eq!(pitches(&e, 0, 0)[0], "A5");
        e.add_grace(false);
        assert_eq!(e.score().event(e.events()[0]).unwrap().before.notes[0].notes[0].pitch.to_string(), "A5");
        e.score().check().unwrap();
    }

    #[test]
    fn ornaments_are_put_on_and_signed_as_the_player_reads_them() {
        let mut e = editor();
        e.set_base(Base::Half);
        enter(&mut e, 1, &[Step::D, Step::G]);
        let at = |q| Loc { staff: staff(1), measure: 0, voice: 0, at: Frac::new(q, 4) };
        e.selection = Selection::Span { from: at(0), to: at(2) };
        e.ornament(OrnamentKind::Trill);
        let all = |e: &Editor| -> Vec<Option<Ornament>> { e.score().voice(staff(1), 0, 0).iter().map(|e| e.ornament).collect() };
        assert!(all(&e).iter().all(|o| o.is_some_and(|o| o.line)));
        // An F natural above a clarinet's written E sounds as E flat.
        let written = e.score().event(at(0)).unwrap().top().unwrap();
        e.selection = Selection::Note(Elem::new(at(0), Some(written)));
        e.ornament_sign(true, Some(-1));
        assert_eq!(e.selected_ornament().unwrap().above, Some(-1));
        let near = e.score().neighbour(at(0), true).unwrap().transpose(Interval::new(1, 2));
        assert_eq!((near.alter, near.diatonic()), (-1, written.transpose(Interval::new(1, 2)).diatonic() + 1));
        e.ornament_sign(true, None);
        e.ornament_line(false);
        assert_eq!(all(&e)[0], Some(Ornament::new(OrnamentKind::Trill)));
        // Another takes its place, and the same again takes it off.
        e.ornament(OrnamentKind::Turn);
        assert_eq!(all(&e)[0].unwrap().kind, OrnamentKind::Turn);
        e.ornament(OrnamentKind::Turn);
        assert_eq!(all(&e)[0], None);
        // Between notes selected together, and not from the last to what follows.
        e.selection = Selection::Span { from: at(0), to: at(2) };
        e.glissando();
        let slides: Vec<bool> = e.score().voice(staff(1), 0, 0).iter().map(|e| e.gliss).collect();
        assert_eq!(slides, [true, false]);
        e.glissando();
        assert!(!e.score().event(at(0)).unwrap().gliss);
        e.arpeggio(Arpeggio::Down);
        e.arpeggio(Arpeggio::Down);
        assert_eq!(e.score().event(at(0)).unwrap().arpeggio, None);
        e.score().check().unwrap();
    }

    #[test]
    fn every_part_is_exported_at_once() {
        let mut e = Editor::new(demo());
        e.view.concert = true;
        let before = e.view.clone();
        let all = e.pdfs();
        let n = e.score().parts.len();
        assert_eq!(all.len(), n + 1);
        assert_eq!(all[0].0, "00 Score");
        assert!(all[1..].iter().enumerate().all(|(i, a)| a.0 == format!("{:02} {}", i + 1, e.score().parts[i].instrument.name)));
        let bytes = e.pdf_of_parts();
        let text = String::from_utf8_lossy(&bytes);
        let kids = text.split("/Kids [").nth(1).and_then(|t| t.split(']').next()).unwrap();
        let pages: Vec<&str> = kids.split(" 0 R").map(str::trim).filter(|p| !p.is_empty()).collect();
        // A list of every part, each on a page with an odd number.
        let starts: Vec<usize> = text.split("/Dest [").skip(1).map(|t| pages.iter().position(|p| *p == t.split(' ').next().unwrap()).unwrap()).collect();
        assert_eq!(starts.len(), n);
        assert!(starts.is_sorted() && starts.iter().all(|s| s % 2 == 0), "{starts:?}");
        assert_eq!(e.view, before);
    }

    #[test]
    fn marks_are_moved_apart_in_the_score_and_in_a_part() {
        let mut e = Editor::new(demo());
        let at = e.score().staff_ids().flat_map(|staff| (0..6).map(move |measure| Loc { staff, measure, voice: 0, at: Frac::ZERO }));
        let at = at.into_iter().find(|l| e.score().event(*l).is_some_and(|e| e.dynamic.is_some())).unwrap();
        e.selection = Selection::Dynamic(at);
        assert_eq!(e.mark_moved(), Some([0, 0]));
        // A drag is one step to undo.
        assert!(e.move_mark_to([10, 0], false));
        assert!(e.move_mark_to([20, -8], true));
        assert!(!e.move_mark_to([20, -8], true));
        e.step(1);
        e.select_beside(-1);
        assert_eq!(e.mark_moved(), Some([15, -3]));
        e.view.parts = vec![at.staff.part];
        assert_eq!(e.mark_moved(), Some([0, 0]));
        e.view = View::full(e.score(), false);
        e.undo();
        e.undo();
        e.undo();
        e.selection = Selection::Dynamic(at);
        assert_eq!(e.mark_moved(), Some([0, 0]));
        assert!(!e.doc.can_undo());
        // It is changed and removed like any other mark, and its note stays.
        e.dynamic(Some(Dynamic::Pp), None);
        assert_eq!((e.score().event(at).unwrap().dynamic, e.selection), (Some(Dynamic::Pp), Selection::Dynamic(at)));
        e.delete();
        let ev = e.score().event(at).unwrap();
        assert!(ev.dynamic.is_none() && !ev.is_rest() && e.selection == Selection::None);
    }

    #[test]
    fn chords_are_shared_out_among_the_staves_selected() {
        let mut e = Editor::new(Score::new("", vec![instrument("violin").unwrap(); 3], 2, TimeSig::new(4, 4), Key::new(0)));
        let chord: Vec<Pitch> = ["C4", "E4", "G4"].iter().map(|p| p.parse().unwrap()).collect();
        e.doc.edit(|t| t.enter(Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::ZERO }, Dur::new(Base::Whole), &chord));
        assert!(!e.can_share_out());
        e.selection = Selection::Measures { from: (staff(0), 0), to: (staff(0), 0) };
        e.copy();
        e.selection = Selection::Measures { from: (staff(0), 1), to: (staff(2), 1) };
        assert!(e.can_share_out());
        e.share_out();
        assert_eq!([0, 1, 2].map(|p| pitches(&e, p, 1)), [["G4"], ["E4"], ["C4"]]);
        assert_eq!(e.selection, Selection::Measures { from: (staff(0), 1), to: (staff(2), 1) });
        // And together again on one.
        e.copy();
        e.selection = Selection::Measures { from: (staff(1), 0), to: (staff(1), 0) };
        e.share_out();
        assert_eq!(pitches(&e, 1, 0), ["C4+E4+G4"]);
        e.doc.undo();
        assert_ne!(pitches(&e, 1, 0), ["C4+E4+G4"]);
    }

    #[test]
    fn selected_measures_repeat_what_was_before_them() {
        let mut e = editor();
        e.edit(|t| t.append_measures(1));
        e.set_base(Base::Whole);
        enter(&mut e, 0, &[Step::C]);
        assert!(!e.can_repeat(1) && !e.has_repeats());
        e.selection = Selection::Measures { from: (staff(0), 1), to: (staff(0), 2) };
        assert!(e.can_repeat(1) && !e.can_repeat(2));
        e.repeat_before(1);
        assert!(e.has_repeats());
        let sign = |e: &Editor, m| e.score().repeats(staff(0), m);
        assert_eq!([sign(&e, 1), sign(&e, 2)], [Some(1), Some(1)]);
        // Notes written there take the place of the sign.
        e.write_out();
        assert_eq!(e.score().voice(staff(0), 2, 0), e.score().voice(staff(0), 0, 0));
        assert!(!e.has_repeats());
        e.undo();
        e.undo();
        assert_eq!(sign(&e, 1), None);
        e.selection = Selection::Measures { from: (staff(0), 0), to: (staff(0), 0) };
        e.repeat_before(1);
        assert!(e.notice.is_some());
    }

    #[test]
    fn selected_measures_and_notes_are_stretched() {
        let mut e = editor();
        e.set_base(Base::Half);
        enter(&mut e, 0, &[Step::C, Step::D]);
        e.selection = Selection::Measures { from: (staff(0), 0), to: (staff(0), 0) };
        e.stretch(true);
        assert!(matches!(e.selection, Selection::Measures { from: (_, 0), to: (_, 1) }));
        let lens = |e: &Editor, m| e.score().voice(staff(0), m, 0).iter().map(|e| e.dur.len()).collect::<Vec<_>>();
        assert_eq!([lens(&e, 0), lens(&e, 1)], [vec![Frac::new(1, 1)], vec![Frac::new(1, 1)]]);
        let loc = Loc { staff: staff(0), measure: 1, voice: 0, at: Frac::ZERO };
        e.selection = Selection::Note(Elem { loc, grace: None, pitch: e.score().event(loc).unwrap().top() });
        e.stretch(false);
        assert_eq!(lens(&e, 1), [Frac::new(1, 2), Frac::new(1, 2)]);
        assert!(matches!(e.selection, Selection::Note(_)));
        e.selection = Selection::None;
        e.stretch(false);
        assert!(e.notice.is_some());
    }

    #[test]
    fn a_grace_note_is_tied_and_ornamented_by_itself() {
        let mut e = editor();
        e.set_base(Base::Half);
        enter(&mut e, 0, &[Step::C]);
        let loc = Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::ZERO };
        let main = e.score().event(loc).unwrap().notes[0].pitch;
        e.edit(|t| t.set_graces(loc, false, |g| g.notes = vec![Grace::new(Dur::new(Base::Eighth), [main])]));
        let id = GraceId { after: false, index: 0 };
        e.selection = Selection::Note(Elem { loc, grace: Some(id), pitch: Some(main) });
        e.tie();
        e.ornament(OrnamentKind::Turn);
        let event = e.score().event(loc).unwrap();
        assert_eq!((event.grace_tie(id, main), event.ornament), (Some(None), None));
        assert_eq!((e.ornament_shown(), e.selected_ornament()), (Some(OrnamentKind::Turn), None));
        e.tie();
        e.ornament(OrnamentKind::Turn);
        assert_eq!(e.score().event(loc).unwrap().before.notes, [Grace::new(Dur::new(Base::Eighth), [main])]);
        // Nothing to tie to once it is moved.
        e.edit(|t| t.repitch_grace(loc, id, main, "D4".parse().unwrap()));
        e.selection = Selection::Note(Elem { loc, grace: Some(id), pitch: Some("D4".parse().unwrap()) });
        e.tie();
        assert!(e.notice.is_some());
    }

    #[test]
    fn a_section_is_divided_written_in_and_put_together_again() {
        let mut e = editor();
        e.set_base(Base::Whole);
        enter(&mut e, 0, &[Step::C, Step::D]);
        let before = e.score().parts[0].staves[0].clone();
        // Not the harp, which has two staves already.
        select_measures(&mut e, (2, 0), (2, 0));
        assert!(e.can_divide().is_empty() && e.can_unite().is_empty());
        select_measures(&mut e, (0, 0), (0, 0));
        assert_eq!((e.can_divide(), e.can_unite()), (vec![staff(0)], vec![]));
        e.divide();
        let second = StaffId { part: 0, staff: 1 };
        assert_eq!(e.selection, Selection::Measures { from: (staff(0), 0), to: (second, 0) });

        // Writing past where it ends goes on for everyone.
        e.selection = Selection::Measures { from: (second, 0), to: (second, 0) };
        e.start_writing();
        e.type_step(Step::A);
        assert_eq!((e.cursor.staff, e.cursor.measure), (staff(0), 1));
        e.stop_writing();
        assert_eq!(e.score().voice(second, 0, 0)[0].notes[0].pitch.step, Step::A);
        select_measures(&mut e, (0, 1), (0, 1));
        assert!(e.can_unite().is_empty());

        select_measures(&mut e, (0, 0), (0, 1));
        assert_eq!(e.can_unite(), [0]);
        e.unite();
        assert_eq!(e.score().parts[0].staves.len(), 1);
        assert_eq!(e.score().voice(staff(0), 0, 0)[0].notes.len(), 2, "a chord of what each had");
        (0..3).for_each(|_| e.undo());
        assert_eq!(e.score().parts[0].staves, [before]);
    }

    #[test]
    fn copying_takes_what_is_selected_and_repeating_goes_on_from_it() {
        let mut e = editor();
        let at = |part, measure, beat| Loc { staff: staff(part), measure, voice: 0, at: Frac::new(beat, 4) };
        let put = |e: &mut Editor, beat, p: &str| {
            e.edit(|t| t.enter(at(0, 0, beat), Dur::new(Base::Quarter), &[p.parse().unwrap()]));
        };
        put(&mut e, 0, "C5");
        put(&mut e, 1, "D5");
        e.selection = Selection::Span { from: at(0, 0, 1), to: at(0, 0, 0) };
        e.copy();
        assert_eq!(e.notice.as_deref(), Some("Copied 2 notes."));
        // Again and again, over the barline.
        e.repeat();
        assert_eq!(pitches(&e, 0, 0), ["C5", "D5", "C5", "D5"]);
        e.repeat();
        assert_eq!(e.selection, Selection::Span { from: at(0, 1, 0), to: at(0, 1, 1) });
        // Onto two staves at once, as one step.
        e.selection = Selection::Measures { from: (staff(0), 1), to: (staff(1), 1) };
        e.paste();
        assert_eq!([pitches(&e, 0, 1), pitches(&e, 1, 1)].map(|p| p[..2].join(" ")), ["C5 D5", "C5 D5"]);
        e.undo();
        assert!(pitches(&e, 1, 1).is_empty());

        // One measure of one staff goes to all those selected.
        e.selection = Selection::Measures { from: (staff(0), 0), to: (staff(0), 0) };
        e.copy();
        e.selection = Selection::Measures { from: (staff(0), 1), to: (staff(1), 1) };
        e.paste();
        assert_eq!([pitches(&e, 0, 1), pitches(&e, 1, 1)].map(|p| p.join(" ")), ["C5 D5 C5 D5", "C5 D5 C5 D5"]);
        // Repeating them adds the measure it needs.
        e.repeat();
        assert_eq!(e.score().measures.len(), 3);
        assert_eq!(pitches(&e, 1, 2), ["C5", "D5", "C5", "D5"]);

        // A dynamic by itself, and a cut that leaves a rest.
        e.edit(|t| t.set_dynamic(at(0, 0, 0), Some(Dynamic::Ff)));
        e.selection = Selection::Dynamic(at(0, 0, 0));
        e.cut();
        assert_eq!(e.score().event(at(0, 0, 0)).unwrap().dynamic, None);
        e.selection = Selection::Note(Elem::new(at(0, 0, 3), Some("D5".parse().unwrap())));
        e.paste();
        assert_eq!(e.score().event(at(0, 0, 3)).unwrap().dynamic, Some(Dynamic::Ff));
        e.cut();
        assert!(e.score().event(at(0, 0, 3)).unwrap().is_rest());
        e.paste();
        assert_eq!(pitches(&e, 0, 0), ["C5", "D5", "C5", "D5"]);
        e.score().check().unwrap();
    }

    #[test]
    fn fingers_go_from_note_to_note() {
        let mut e = editor();
        let at = |beat| Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::new(beat, 4) };
        let p = |s: &str| s.parse::<Pitch>().unwrap();
        e.edit(|t| {
            t.enter(at(0), Dur::new(Base::Quarter), &[p("D4"), p("B4")]);
            t.enter(at(2), Dur::new(Base::Quarter), &[p("G4")]);
        });
        e.selection = Selection::Note(Elem::new(at(0), Some(p("D4"))));
        // Up the chord, then over a rest.
        for n in [0, 1, 3] {
            e.set_finger(Finger::new(n));
        }
        let fingers = |e: &Editor, l| e.score().event(l).unwrap().notes.iter().map(|n| n.finger.map(|f| f.to_string()).unwrap_or_default()).collect::<Vec<_>>().join(" ");
        assert_eq!((fingers(&e, at(0)), fingers(&e, at(2))), ("0 1".into(), "3".into()));
        // The last one stays selected, and the same again takes it away.
        assert_eq!(e.fingered().unwrap().finger, Finger::new(3));
        e.set_finger(Finger::new(3));
        assert_eq!(e.fingered().unwrap().finger, None);
    }

    #[test]
    fn a_recording_is_written_as_the_player_reads_it_and_selected() {
        let mut e = Editor::new(Score::new("", vec![instrument("clarinet-bb").unwrap(), instrument("flute").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)));
        e.view.concert = false;
        assert_eq!(e.recording_place(), None, "there are two staves to choose from");
        let staff = StaffId { part: 0, staff: 0 };
        e.selection = Selection::Measures { from: (staff, 1), to: (staff, 2) };
        assert_eq!(e.recording_place(), Some((staff, 0, 1)));
        let struck = [Struck { key: 60, down: 0.0, up: 0.48 }, Struck { key: 64, down: 0.51, up: 1.0 }];
        assert!(e.write_take(staff, 0, 1, &struck, Base::N16));
        let sounding: Vec<String> = e.score().voice(staff, 1, 0).iter().map(|e| e.notes[0].pitch.to_string()).collect();
        assert_eq!(sounding, ["Bb3", "D4"], "a clarinet in B flat");
        assert_eq!(e.selection, Selection::Measures { from: (staff, 1), to: (staff, 1) });
        assert!(!e.write_take(staff, 0, 1, &[], Base::N16));
        e.undo();
        assert!(e.score().staff_measure(staff, 1).is_silent());
    }
}

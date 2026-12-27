//! Which notes need an accidental, and which have one as a reminder.

use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// An accidental a note doesn't need, or how one is written that it does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reminder {
    /// An accidental only where it is needed.
    #[default]
    None,
    Shown,
    /// In parentheses.
    Bracketed,
}

/// The notes of an event that are read together.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Side {
    First,
    /// Of a two-note tremolo.
    Second,
    Grace(GraceId),
}

/// A note as it is read in its measure.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ReadNote {
    /// The staff it belongs to.
    pub staff: StaffId,
    pub voice: usize,
    /// Which event of the voice it is in.
    pub event: usize,
    pub side: Side,
    pub sounding: Pitch,
    /// Where it stands on the staff, under an octave line too.
    pub written: Pitch,
    /// Held from the measure before.
    pub tied_in: bool,
    /// It has to have an accidental.
    pub needed: bool,
    /// It has one, in parentheses or not.
    pub sign: Option<bool>,
}

/// How a staff's notes are read: the key, the notes as they are written, and those held from the
/// measure before by a voice of a staff.
pub struct Eyes<'a> {
    pub key: Key,
    pub written: &'a dyn Fn(Pitch, Frac) -> Pitch,
    pub held: &'a dyn Fn(StaffId, usize) -> Vec<Pitch>,
}

impl Eyes<'_> {
    /// Every note of what a staff shows, in the order it is read, across voices. With `remind`, notes
    /// after another that was altered differently have an accidental too, even if that was one of
    /// `before`: how each note, by its place on the staff, was last altered in the measure before.
    pub fn read(&self, shown: &[Shown], remind: bool, before: HashMap<i32, i8>) -> Vec<ReadNote> {
        let mut order: Vec<(Moment, usize, Side)> = Vec::new();
        for (i, Shown { at, event: e, .. }) in shown.iter().enumerate() {
            order.push((e.moment(*at, None), i, Side::First));
            if !e.alternate.is_empty() {
                order.push((e.moment(*at + e.dur.len() / Frac::new(2, 1), None), i, Side::Second));
            }
            order.extend(e.all_graces().map(|(id, _)| (e.moment(*at, Some(id)), i, Side::Grace(id))));
        }
        order.sort();
        let mut out = Vec::new();
        // What accidentals say in this measure, and how each note was last heard.
        let mut state: HashMap<i32, i8> = HashMap::new();
        let mut heard = before;
        for (_, i, side) in order {
            let Shown { staff, voice, index: event, at, event: e } = shown[i];
            let held = if event == 0 && side == Side::First { (self.held)(staff, voice) } else { vec![] };
            let notes: Vec<Note> = match side {
                Side::First => e.notes.clone(),
                Side::Second => e.alternate.clone(),
                Side::Grace(id) => e.grace(id).map(|g| g.pitches.iter().map(|p| Note::new(*p)).collect()).unwrap_or_default(),
            };
            for n in notes {
                let written = (self.written)(n.pitch, at);
                let d = written.diatonic();
                let tied_in = held.contains(&n.pitch);
                let needed = !tied_in && written.alter != state.get(&d).copied().unwrap_or_else(|| self.key.alter(written.step));
                let differs = |h: &HashMap<i32, i8>, d: i32| h.get(&d).is_some_and(|a| *a != written.alter);
                let doubtful = || {
                    let elsewhere = state.keys().any(|k| (k - d) % 7 == 0 && differs(&state, *k));
                    differs(&heard, d) || !state.contains_key(&d) && elsewhere
                };
                let sign = match n.reminder {
                    Reminder::Bracketed => Some(true),
                    Reminder::Shown => Some(false),
                    Reminder::None => (needed || remind && !tied_in && doubtful()).then_some(false),
                };
                if sign.is_some() {
                    state.insert(d, written.alter);
                }
                heard.insert(d, written.alter);
                out.push(ReadNote { staff, voice, event, side, sounding: n.pitch, written, tied_in, needed, sign });
            }
        }
        out
    }
}

impl Score {
    /// Every note of a staff in one measure, as its player or, at concert pitch, a conductor reads
    /// it.
    pub fn read(&self, staff: StaffId, measure: usize, concert: bool) -> Vec<ReadNote> {
        let remind = self.style.remind;
        let last = measure.checked_sub(1).filter(|_| remind);
        let same = last.filter(|m| self.written_key(staff.part, *m, concert).1 == self.written_key(staff.part, measure, concert).1);
        let before = same.map(|m| self.read_with(staff, m, concert, false, HashMap::new()));
        let before = before.into_iter().flatten().map(|r| (r.written.diatonic(), r.written.alter)).collect();
        self.read_with(staff, measure, concert, remind, before)
    }

    fn read_with(&self, staff: StaffId, measure: usize, concert: bool, remind: bool, before: HashMap<i32, i8>) -> Vec<ReadNote> {
        let (key, to_written) = self.written_key(staff.part, measure, concert);
        let lines = self.octaves(staff, measure);
        let written = |p: Pitch, at: Frac| {
            let p = p.transpose(to_written);
            Pitch { octave: p.octave - in_octaves(&lines, at), ..p }
        };
        let held = |staff: StaffId, v: usize| {
            let last = measure.checked_sub(1).and_then(|m| self.voice(staff, m, v).last());
            last.map(|e| e.notes.iter().filter(|n| n.tie).map(|n| n.pitch).collect()).unwrap_or_default()
        };
        Eyes { key, written: &written, held: &held }.read(&self.shown(staff, measure), remind, before)
    }
}

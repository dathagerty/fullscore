//! Cues in MusicXML. A cue here only says whose notes to show, while the format has the small notes
//! themselves. They go into the full score, where cues are not for the reader, so they are hidden
//! and in a voice of their own beside the rest. Coming back, they are looked for in the other parts.

use crate::read::{all, child, number, text};
use roxmltree::Node;
use score::*;
use std::collections::{BTreeMap, HashSet};

/// What a cue note is, as far as it can be told on another staff.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Heard {
    /// Semitones.
    Pitch(i32),
    /// Unpitched, by its place on five lines.
    Place(i32),
}

impl Heard {
    /// How many octaves higher this is than another, if they are the same but for that.
    fn over(self, other: Heard) -> Option<i32> {
        match (self, other) {
            (Heard::Pitch(a), Heard::Pitch(b)) => ((a - b) % 12 == 0).then_some((a - b) / 12),
            (Heard::Place(a), Heard::Place(b)) => (a == b).then_some(0),
            _ => None,
        }
    }

    /// Where a note without pitch is.
    pub fn place(n: Node) -> Option<Heard> {
        let u = child(n, "unpitched")?;
        let step = text(u, "display-step").and_then(|s| s.chars().next()).and_then(Step::from_letter)?;
        let octave = number(u, "display-octave")?.clamp(-1.0, 10.0) as i8;
        Some(Heard::Place(Pitch::new(step, 0, octave).diatonic()))
    }
}

/// The cue notes of a file, by where they are and when.
pub type Cues = BTreeMap<(usize, usize, usize), Vec<(Frac, Heard)>>;

/// Everything a staff has in the voice that a cue from it would show.
fn heard(s: &Score, from: StaffId, measure: usize) -> Vec<(Frac, Heard)> {
    let ins = s.parts[from.part].at(measure);
    let what = |n: &Note| match ins.is_kit() {
        true => Heard::Place(n.pitch.diatonic() - if ins.lines == 1 { 4 } else { 0 }),
        false => Heard::Pitch(n.pitch.midi()),
    };
    let voices = &s.staff_measure(from, measure).voices;
    let Some(voice) = voices.iter().find(|v| v.iter().any(|e| !e.is_rest())) else { return vec![] };
    with_onsets(voice).flat_map(|(at, e)| {
        let half = at + e.dur.len() / Frac::new(2, 1);
        let first = e.notes.iter().map(move |n| (at, what(n)));
        first.chain(e.alternate.iter().map(move |n| (half, what(n))))
    }).collect()
}

/// Has every cue show the notes of the part it was taken from, and says how many notes had none.
pub fn settle(score: &mut Score, cues: Cues) -> usize {
    let mut lost = 0;
    for ((part, staff, measure), notes) in cues {
        let id = StaffId { part, staff };
        if !score.staff_measure(id, measure).is_silent() {
            lost += notes.len();
            continue;
        }
        let before = measure.checked_sub(1).and_then(|m| score.staff_measure(id, m).cue);
        let from = score.staff_ids().filter(|f| f.part != part).filter_map(|f| {
            let there = heard(score, f, measure);
            // All of the cue, in whichever octave, and at least half of what is played.
            let (at, first) = notes[0];
            let same = there.iter().filter(|n| n.0 == at).filter_map(|n| first.over(n.1)).any(|octaves| {
                notes.iter().all(|(at, n)| there.iter().any(|o| o.0 == *at && n.over(o.1) == Some(octaves)))
            });
            let count = notes.iter().collect::<HashSet<_>>().len();
            (same && there.len() <= count * 2).then_some((there.len() - count.min(there.len()), before != Some(f), f))
        });
        match from.min_by_key(|f| (f.0, f.1)) {
            Some((.., f)) => score.parts[part].staves[staff].measures[measure].cue = Some(f),
            None => lost += notes.len(),
        }
    }
    lost
}

/// The notes of a cue one after another, those of a tremolo between two notes each by themselves.
pub fn shown(s: &Score, cue: Cue, measure: usize) -> Vec<(usize, Dur, Vec<Note>)> {
    let half = |d: Dur| Dur { base: Base::ALL[(d.base as usize + 1).min(Base::ALL.len() - 1)], ..d };
    s.voice(cue.from, measure, cue.voice).iter().enumerate().flat_map(|(i, e)| {
        if e.alternate.is_empty() {
            vec![(i, e.dur, e.notes.clone())]
        } else {
            vec![(i, half(e.dur), e.notes.clone()), (i, half(e.dur), e.alternate.clone())]
        }
    }).collect()
}

/// Whether a note is only a cue.
pub fn is_cue(n: Node) -> bool {
    all(n, "cue").next().is_some()
}

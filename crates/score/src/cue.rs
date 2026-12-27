//! Cues: what another instrument plays, shown small to a player who rests. A cue only says whose
//! notes to show, so it always shows them as they are now. They are for the part, not the score,
//! and are never played.

use crate::*;

/// What a cue shows in one measure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cue {
    pub from: StaffId,
    /// The voice that is shown.
    pub voice: usize,
    /// How many octaves higher it sounds than it is written for the reader, to suit their clef.
    pub octaves: i8,
    /// Whether it is written as the one who plays it would read it at concert pitch, as when either
    /// has no pitches.
    pub as_played: bool,
}

/// The middle line of a clef.
fn middle(clef: Clef) -> i32 {
    clef.top_line() - 4
}

impl Score {
    /// The cue a player sees in a measure: there is none while they play themselves, or while whoever
    /// it is from rests.
    pub fn cue_in(&self, staff: StaffId, measure: usize) -> Option<Cue> {
        let here = self.staff_measure(staff, measure);
        let from = here.cue.filter(|_| here.is_silent() && self.repeats(staff, measure).is_none())?;
        let sounds = |v: &Vec<Event>| v.iter().any(|e| !e.is_rest());
        let voice = self.staff_measure(from, measure).voices.iter().position(sounds)?;
        let (player, reader) = (self.parts[from.part].at(measure), self.parts[staff.part].at(measure));
        let as_played = player.is_kit() || reader.is_kit();
        let mut octaves = 0;
        if !as_played {
            // Bring what is in the middle of one's staff near the middle of the other's.
            let sounding = |clef, part| middle(clef) - i32::from(self.written_key(part, measure, false).1.diatonic);
            let steps = sounding(player.clef(from.staff), from.part) - sounding(self.clef_at(staff, measure), staff.part);
            octaves = (steps as f32 / 7.0).round().clamp(-3.0, 3.0) as i8;
        }
        Some(Cue { from, voice, octaves, as_played })
    }

    /// Whether a cue from the same place goes on from the measure before.
    pub fn cue_goes_on(&self, staff: StaffId, measure: usize) -> bool {
        let from = |m: usize| self.cue_in(staff, m).map(|c| c.from);
        measure > 0 && from(measure) == from(measure - 1)
    }

    /// Whether every cue is from another part that is there.
    pub(crate) fn check_cues(&self) -> bool {
        self.staff_ids().all(|id| {
            let cues = self.parts[id.part].staves[id.staff].measures.iter().filter_map(|m| m.cue);
            { cues }.all(|c| c.part != id.part && self.parts.get(c.part).is_some_and(|p| c.staff < p.staves.len()))
        })
    }

    /// Every cue from a part: where it is and which staff it shows.
    fn cues_from(&self, part: usize) -> Vec<(StaffId, usize, usize)> {
        let mut out = Vec::new();
        for id in self.staff_ids() {
            for (m, here) in self.parts[id.part].staves[id.staff].measures.iter().enumerate() {
                out.extend(here.cue.filter(|c| c.part == part).map(|c| (id, m, c.staff)));
            }
        }
        out
    }
}

impl Part {
    /// Changes which part each cue in this one is from.
    pub(crate) fn renumber_cues(&mut self, new: impl Fn(usize) -> usize) {
        for m in self.staves.iter_mut().flat_map(|s| &mut s.measures) {
            if let Some(c) = &mut m.cue {
                c.part = new(c.part);
            }
        }
    }
}

impl Tx<'_> {
    /// Shows the player of a staff what another plays in some measures, or no longer does.
    pub fn set_cue(&mut self, staff: StaffId, measures: std::ops::Range<usize>, from: Option<StaffId>) {
        if from.is_some_and(|f| f.part == staff.part) {
            return;
        }
        for measure in measures {
            self.apply(Op::Cue { staff, measure, cue: from });
        }
    }

    /// Takes away the cues from a part, and says what they were.
    pub(crate) fn lift_cues(&mut self, part: usize) -> Vec<(StaffId, usize, usize)> {
        let cues = self.score().cues_from(part);
        cues.iter().for_each(|c| self.apply(Op::Cue { staff: c.0, measure: c.1, cue: None }));
        cues
    }

    /// Puts back cues from a part that may have moved to another place, and may have fewer staves.
    /// `new` says where each of the others is now.
    pub(crate) fn lay_cues(&mut self, cues: Vec<(StaffId, usize, usize)>, part: usize, new: impl Fn(usize) -> usize) {
        for (id, measure, staff) in cues {
            if staff < self.score().parts[part].staves.len() {
                let id = StaffId { part: new(id.part), ..id };
                self.apply(Op::Cue { staff: id, measure, cue: Some(StaffId { part, staff }) });
            }
        }
    }
}

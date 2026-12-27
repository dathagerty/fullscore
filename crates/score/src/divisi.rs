//! Sections that divide: staves beyond those an instrument has, there only for the measures in which
//! its players are given different music.

use crate::*;

/// How many staves a part can have when it is divided.
pub const MOST_STAVES: usize = 4;

const APART: &str = "div.";
const TOGETHER: &str = "unis.";

impl Instrument {
    /// The clef a staff has at first. Those of a divided part have that of the first.
    pub fn clef(&self, staff: usize) -> Clef {
        self.clefs.get(staff).copied().unwrap_or(self.clefs[0])
    }
}

impl Part {
    /// How many staves it always has. Any others are for when it is divided.
    pub fn own_staves(&self) -> usize {
        self.instrument.clefs.len()
    }
    /// Whether it could be divided: several players of one line, not a piano or percussion.
    pub fn divides(&self) -> bool {
        self.own_staves() == 1 && !self.instruments().iter().any(|i| i.is_kit())
    }
}

impl Score {
    /// Whether a staff is there only while its part is divided.
    pub fn is_extra(&self, id: StaffId) -> bool {
        id.staff >= self.parts[id.part].own_staves()
    }

    /// Whether a staff is there in a measure: always, unless it is for when the part is divided.
    pub fn is_there(&self, id: StaffId, measure: usize) -> bool {
        let here = || self.staff_measure(id, measure);
        !self.is_extra(id) || here().divided || !here().is_silent() || !here().directions.is_empty()
    }

    /// Whether a staff comes up in this measure, not having been there in the one before.
    pub fn opens(&self, id: StaffId, measure: usize) -> bool {
        self.is_extra(id) && self.is_there(id, measure) && (measure == 0 || !self.is_there(id, measure - 1))
    }

    /// The staff that the players of one read from in a measure. When they aren't divided, that is the
    /// first of their part.
    pub fn read_by(&self, id: StaffId, measure: usize) -> StaffId {
        if self.is_there(id, measure) { id } else { StaffId { staff: 0, ..id } }
    }
}

impl Tx<'_> {
    /// Gives some of the players of a staff one of their own for these measures. Chords and voices are
    /// shared out between the two, and a single line goes to both. Returns the new staff, unless there
    /// are too many or this can't be divided.
    pub fn divide(&mut self, id: StaffId, measures: std::ops::Range<usize>) -> Option<StaffId> {
        let score = self.score();
        let mut part = score.parts[id.part].clone();
        if !part.divides() || measures.is_empty() || !measures.clone().all(|m| score.is_there(id, m)) {
            return None;
        }
        let free = |s: &usize| measures.clone().all(|m| !score.is_there(StaffId { staff: *s, ..id }, m));
        let staff = (1..part.staves.len()).find(free).unwrap_or(part.staves.len());
        if staff >= MOST_STAVES {
            return None;
        }
        let clip = score.copy(&[id], measures.clone());
        let clef = score.clef_at(id, measures.start);
        let after = self.clefs_after(id.part, measures.end);
        if staff == part.staves.len() {
            part.staves.push(Staff { room: Room::default(), measures: vec![StaffMeasure::default(); score.measures.len()] });
        }
        for m in measures.clone() {
            let from = part.staves[id.staff].measures[m].clone();
            let to = &mut part.staves[staff].measures[m];
            *to = StaffMeasure { divided: true, clef: from.clef, clefs: from.clefs, ..StaffMeasure::default() };
        }
        part.staves[staff].measures[measures.start].clef = None;
        self.replace_part(id.part, part);

        let new = StaffId { staff, ..id };
        self.keep_clef(new, measures.start, clef);
        self.keep_clefs(after, measures.end);
        if clip.is_one_line() {
            self.paste(&clip, new, measures.start);
        } else {
            let (shares, _) = clip.arranged(2);
            for (to, share) in [id, new].into_iter().zip(&shares) {
                self.paste(share, to, measures.start);
            }
        }
        self.word_edges(id.part, &measures);
        Some(new)
    }

    /// Puts a divided part back on its first staff for these measures. Returns whether it was divided,
    /// and how many stretches of a line found no room.
    pub fn unite(&mut self, part: usize, measures: std::ops::Range<usize>) -> Option<usize> {
        let score = self.score();
        let ids: Vec<StaffId> = (0..score.parts[part].staves.len()).map(|staff| StaffId { part, staff }).collect();
        let there: Vec<StaffId> = ids.into_iter().filter(|id| measures.clone().any(|m| score.is_there(*id, m))).collect();
        if there.len() < 2 || !score.parts[part].divides() {
            return None;
        }
        let first = there[0];
        let (gathered, lost) = score.copy(&there, measures.clone()).arranged(1);
        let mut all = score.parts[part].clone();
        let after = self.clefs_after(part, measures.end);
        for m in measures.clone() {
            there[1..].iter().for_each(|id| all.staves[id.staff].measures[m] = StaffMeasure::default());
        }
        // Staves that are no longer used go.
        while all.staves.len() > 1 && all.staves.last().is_some_and(|s| s.measures.iter().all(|m| !m.divided && m.is_silent() && m.directions.is_empty())) {
            all.staves.pop();
        }
        let left = all.staves.len();
        self.replace_part(part, all);
        self.keep_clefs(after, measures.end);
        gathered.iter().for_each(|c| { self.paste(c, first, measures.start); });
        for id in there[1..].iter().filter(|id| id.staff < left) {
            // What goes on after it can no longer be tied to.
            if let Some(before) = measures.start.checked_sub(1) {
                (0..VOICES).for_each(|v| self.clean_ties(*id, before, v));
            }
        }
        self.word_edges(part, &measures);
        Some(lost)
    }

    /// The clefs that staves for a divided part go on with from a measure.
    fn clefs_after(&self, part: usize, measure: usize) -> Vec<(StaffId, Clef)> {
        let s = self.score();
        let extra = (1..s.parts[part].staves.len()).map(|staff| StaffId { part, staff });
        extra.filter(|_| measure < s.measures.len()).map(|id| (id, s.clef_at(id, measure))).collect()
    }

    fn keep_clefs(&mut self, clefs: Vec<(StaffId, Clef)>, measure: usize) {
        for (id, clef) in clefs {
            if id.staff < self.score().parts[id.part].staves.len() {
                self.keep_clef(id, measure, clef);
            }
        }
    }

    fn keep_clef(&mut self, id: StaffId, measure: usize, clef: Clef) {
        if self.score().clef_at(id, measure) != clef {
            self.set_clef(id, measure, Some(clef));
        }
    }

    /// Has the words say at both ends of these measures whether the part divides or comes together.
    fn word_edges(&mut self, part: usize, measures: &std::ops::Range<usize>) {
        let first = StaffId { part, staff: 0 };
        for m in [measures.start, measures.end] {
            let s = self.score();
            if m >= s.measures.len() {
                continue;
            }
            let staves = |m: usize| (0..s.parts[part].staves.len()).filter(|staff| s.is_there(StaffId { part, staff: *staff }, m)).count();
            let (before, now) = (m.checked_sub(1).map_or(1, staves), staves(m));
            for (word, fits) in [(APART, now > before), (TOGETHER, now == 1 && before > 1)] {
                if fits { self.say(first, m, word) } else { self.unsay(first, m, word) }
            }
        }
    }

    fn say(&mut self, id: StaffId, measure: usize, word: &str) {
        let kind = DirectionKind::Technique(word.into());
        if !self.score().staff_measure(id, measure).directions.iter().any(|d| d.at.is_zero() && d.kind == kind) {
            self.add_direction(id, measure, Direction::new(Frac::ZERO, kind));
        }
    }

    fn unsay(&mut self, id: StaffId, measure: usize, word: &str) {
        let Some(here) = self.score().measures.get(measure).map(|_| self.score().staff_measure(id, measure)) else { return };
        let is = |d: &Direction| d.at.is_zero() && matches!(&d.kind, DirectionKind::Technique(t) if t == word);
        if let Some(index) = here.directions.iter().position(is) {
            self.remove_direction(DirectionId { staff: id, measure, index });
        }
    }
}

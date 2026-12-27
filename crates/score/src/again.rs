//! Measures with a sign to play again what was before.
//!
//! Such a measure has no notes, only how many measures back those are that it stands for. They can't
//! be out of step: whoever changes the first changes them all.

use crate::excerpt::enclose;
use crate::*;
use std::borrow::Cow;
use std::ops::Range;

/// How many measures a sign can repeat.
pub const REPEATED: [u8; 3] = [1, 2, 4];

/// Where the sign is that stands for a measure and those with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Again {
    /// In the middle of this measure.
    Middle,
    /// On the barline at its end.
    End,
}

impl StaffMeasure {
    /// Takes the notes out, but leaves the dynamics they had.
    pub fn silence(&mut self) {
        for voice in std::mem::take(&mut self.voices) {
            let loud = with_onsets(&voice).filter_map(|(at, e)| Some(Direction::new(at, DirectionKind::Dynamic(e.dynamic?))));
            self.directions.extend(loud.collect::<Vec<_>>());
        }
        self.directions.sort_by_key(Direction::order);
    }

    /// Whether the notes are those of another measure, however they are written and slurred.
    pub fn sounds_like(&self, o: &StaffMeasure) -> bool {
        let note = |e: &Event| {
            let pitches: Vec<Pitch> = e.notes.iter().map(|n| n.pitch).collect();
            let small = |after| e.graces(after).notes.iter().map(|g| (g.dur, g.pitches().collect::<Vec<_>>())).collect::<Vec<_>>();
            (e.dur, pitches, e.artics.clone(), e.ornament.map(|o| o.kind), e.tremolo, small(false), small(true))
        };
        self.voices.iter().zip(&o.voices).all(|(a, b)| a.iter().map(note).eq(b.iter().map(note)))
    }
}

/// Writes the notes in where there are signs. Those are kept, but for what `fits` says can't be.
pub(crate) fn fill(measures: &mut [StaffMeasure], fits: impl Fn(usize, usize) -> bool) {
    // Where the notes of each really are.
    let mut roots: Vec<usize> = (0..measures.len()).collect();
    for m in 0..measures.len() {
        let here = &measures[m];
        let back = here.repeats.map(usize::from).filter(|n| here.is_silent() && *n > 0 && *n <= m && fits(m, *n));
        let Some(n) = back else {
            measures[m].repeats = None;
            continue;
        };
        roots[m] = roots[m - n];
        let mut voices = measures[roots[m]].voices.clone();
        for v in &mut voices {
            enclose(v);
            for e in v {
                e.lyrics.clear();
                e.dynamic = None;
                e.dynamic_moved = Moved::default();
            }
        }
        measures[m].voices = voices;
    }
    for m in (1..measures.len()).filter(|m| roots[m - 1] != m - 1) {
        for v in 0..VOICES {
            let Some(next) = measures[m].voices[v].first().map(|e| e.notes.iter().map(|n| n.pitch).collect::<Vec<_>>()) else { continue };
            let held: Vec<Pitch> = measures[roots[m - 1]].voices[v].last().map_or(vec![], |e| e.notes.iter().filter(|n| n.tie).map(|n| n.pitch).collect());
            if let Some(e) = measures[m - 1].voices[v].last_mut() {
                e.notes.iter_mut().for_each(|n| n.tie = held.contains(&n.pitch) && next.contains(&n.pitch));
            }
        }
    }
}

impl Score {
    fn could_repeat(&self, part: usize, m: usize, n: usize) -> bool {
        let p = &self.parts[part];
        n <= m && self.measures[m].len() == self.measures[m - n].len() && p.at(m).kit == p.at(m - n).kit
    }

    /// How many measures back the one is that is to be played again here, if there is a sign for it.
    pub fn repeats(&self, id: StaffId, m: usize) -> Option<usize> {
        let here = self.staff_measure(id, m);
        here.repeats.filter(|_| here.is_silent()).map(usize::from).filter(|n| *n > 0 && self.could_repeat(id.part, m, *n))
    }

    /// The place of a measure among those that one sign stands for, if they are all there.
    fn in_group(&self, id: StaffId, m: usize) -> Option<(usize, usize, bool)> {
        let n = self.repeats(id, m)?;
        let same = |m: &usize| self.repeats(id, *m) == Some(n);
        let place = (0..m).rev().take_while(same).count() % n;
        let first = m - place;
        Some((n, place, first + n <= self.measures.len() && (first..first + n).all(|m| same(&m))))
    }

    /// The sign to write for a measure and those with it, if it is written here.
    pub fn again(&self, id: StaffId, m: usize) -> Option<(usize, Again)> {
        let (n, place, whole) = self.in_group(id, m)?;
        match (whole && n > 1, place) {
            (true, p) if p + 1 == n / 2 => Some((n, Again::End)),
            (false, 0) => Some((n, Again::Middle)),
            _ => None,
        }
    }

    /// Whether a sign for several measures stands for this one and the one before.
    pub fn parts_a_sign(&self, id: StaffId, m: usize) -> bool {
        self.in_group(id, m).is_some_and(|(_, place, whole)| whole && place > 0)
    }

    /// The score with the notes wherever there is a sign to play what was before. The signs are still
    /// there, where they mean something.
    pub fn written_out(&self) -> Cow<'_, Score> {
        if self.staff_ids().all(|id| (0..self.measures.len()).all(|m| self.staff_measure(id, m).repeats.is_none())) {
            return Cow::Borrowed(self);
        }
        let mut out = self.clone();
        for id in self.staff_ids() {
            fill(&mut out.parts[id.part].staves[id.staff].measures, |m, n| self.could_repeat(id.part, m, n));
        }
        Cow::Owned(out)
    }
}

impl Tx<'_> {
    /// Puts signs in measures, in place of what is there, to play again as many as `n` before them.
    /// Refuses if they can't be shared out in as many, or have another length.
    pub fn repeat_before(&mut self, staves: &[StaffId], measures: Range<usize>, n: u8) -> bool {
        let back = usize::from(n);
        let fits = |id: &StaffId| measures.clone().all(|m| self.score().could_repeat(id.part, m, back));
        if !REPEATED.contains(&n) || measures.is_empty() || !measures.len().is_multiple_of(back) || !staves.iter().all(fits) {
            return false;
        }
        for &staff in staves {
            for measure in measures.clone() {
                let mut here = self.score().staff_measure(staff, measure).clone();
                here.silence();
                (0..VOICES).for_each(|v| self.set_voice(staff, measure, v, vec![]));
                self.set_directions(staff, measure, here.directions);
                self.apply(Op::Cue { staff, measure, cue: None });
                self.apply(Op::Repeats { staff, measure, repeats: Some(n) });
            }
        }
        true
    }

    /// Writes the notes in place of such signs. Returns whether there were any.
    pub fn write_out(&mut self, staves: &[StaffId], measures: Range<usize>) -> bool {
        let places: Vec<(StaffId, usize)> = staves.iter().flat_map(|s| measures.clone().map(|m| (*s, m))).filter(|(s, m)| self.score().staff_measure(*s, *m).repeats.is_some()).collect();
        if places.is_empty() {
            return false;
        }
        let full = self.score().written_out().into_owned();
        for &(staff, measure) in &places {
            for (voice, events) in full.staff_measure(staff, measure).voices.iter().enumerate() {
                self.apply(Op::Voice { staff, measure, voice, events: events.clone() });
            }
            self.apply(Op::Repeats { staff, measure, repeats: None });
        }
        for (staff, m) in places {
            (0..VOICES).for_each(|v| self.clean_ties(staff, m, v));
        }
        true
    }

    /// Writes out what is repeated across the start of a measure, before something changes there.
    pub(crate) fn part_repeats(&mut self, at: usize) {
        let end = (at + usize::from(REPEATED[2])).min(self.score().measures.len());
        for id in self.score().staff_ids().collect::<Vec<_>>() {
            for m in at..end {
                if self.score().repeats(id, m).is_some_and(|n| m - n < at) {
                    self.write_out(&[id], m..m + 1);
                }
            }
        }
    }
}

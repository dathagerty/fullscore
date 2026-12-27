//! Copying from any moment to any other, rather than whole measures.

use crate::edit::{filled, respell};
use crate::*;

/// Notes copied from one voice, with the marks of the staff during them, or a mark by itself.
#[derive(Clone, Debug)]
pub struct Excerpt {
    pub(crate) events: Vec<Event>,
    /// By how long after the start they are.
    pub(crate) marks: Vec<(Frac, Direction)>,
}

impl Excerpt {
    pub fn mark(mark: &Direction) -> Self {
        Excerpt { events: vec![], marks: vec![(Frac::ZERO, mark.clone())] }
    }
    /// How many notes, chords and rests there are.
    pub fn count(&self) -> usize {
        self.events.len()
    }
}

/// Keeps only slurs with both ends, and nothing that leads on from the last.
pub(crate) fn enclose(events: &mut [Event]) {
    for phrase in [false, true] {
        let mut open: Option<usize> = None;
        for i in 0..events.len() {
            let (start, end) = events[i].slur_ends_mut(phrase);
            if *end && open.take().is_none() {
                *end = false;
            }
            if *start && let Some(before) = open.replace(i) {
                *events[before].slur_ends_mut(phrase).0 = false;
            }
        }
        if let Some(i) = open {
            *events[i].slur_ends_mut(phrase).0 = false;
        }
    }
    events.iter_mut().for_each(|e| e.leaps.clear());
    if let Some(e) = events.last_mut() {
        e.gliss = false;
        e.notes.iter_mut().for_each(|n| n.tie = false);
    }
}

impl Score {
    /// Where an event starts and ends in its measure, or the whole tuplet it is in.
    pub(crate) fn around(&self, l: Loc) -> Option<(Frac, Frac)> {
        let events = self.voice(l.staff, l.measure, l.voice);
        let onset = |i: usize| events[..i].iter().map(|e| e.dur.len()).sum::<Frac>();
        let i = with_onsets(events).position(|(at, _)| at == l.at)?;
        let group = tuplet_groups(events).into_iter().map(|g| g.0).find(|g| g.contains(&i)).unwrap_or(i..i + 1);
        Some((onset(group.start), onset(group.end)))
    }

    /// Copies from one event to another in the same voice, both included and tuplets whole. Also
    /// gives the place where what was copied ends.
    pub fn excerpt(&self, a: Loc, b: Loc) -> Option<(Excerpt, Loc)> {
        let (from, to) = if (b.measure, b.at) < (a.measure, a.at) { (b, a) } else { (a, b) };
        if (from.staff, from.voice) != (to.staff, to.voice) {
            return None;
        }
        let (start, end) = (self.around(from)?.0, self.around(to)?.1);
        let mut out = Excerpt { events: vec![], marks: vec![] };
        let mut before = Frac::ZERO;
        for m in from.measure..=to.measure {
            let info = &self.measures[m];
            let here = if m == from.measure { start } else { Frac::ZERO }..if m == to.measure { end } else { info.len() };
            let events = filled(self.voice(from.staff, m, from.voice), info, self.late(m));
            out.events.extend(with_onsets(&events).filter(|(at, _)| here.contains(at)).map(|(_, e)| e.clone()));
            let marks = self.staff_measure(from.staff, m).directions.iter().filter(|d| here.contains(&d.at));
            out.marks.extend(marks.map(|d| (before + d.at - here.start, d.clone())));
            before = before + here.end - here.start;
        }
        for (at, d) in &mut out.marks {
            if let Some(len) = d.kind.len_mut() {
                *len = (*len).min(before - *at);
            }
        }
        enclose(&mut out.events);
        Some((out, Loc { at: end, ..to }))
    }
}

impl Tx<'_> {
    /// Writes an excerpt from a moment on, in place of what is there, adding measures at the end if
    /// needed. Gives where the first and last of it are, or `None`, having changed things, if it
    /// can't be written there: see [`Document::attempt`].
    pub fn paste_excerpt(&mut self, loc: Loc, excerpt: &Excerpt) -> Option<(Loc, Loc)> {
        struct Bar {
            at: Loc,
            len: Frac,
            events: Vec<Event>,
        }
        let mut bars: Vec<Bar> = Vec::new();
        let mut place = loc;
        let groups = tuplet_groups(&excerpt.events);
        for (i, e) in excerpt.events.iter().enumerate() {
            let mut left = e.dur.len();
            let mut durs = Vec::new();
            let mut cuts = Vec::new();
            while !left.is_zero() {
                if place.at >= self.score.measures[place.measure].len() {
                    place = Loc { measure: place.measure + 1, at: Frac::ZERO, ..place };
                    if place.measure == self.score.measures.len() {
                        self.append_measures(1);
                    }
                }
                let info = &self.score.measures[place.measure];
                let room = info.len() - place.at;
                // No barline can part a tuplet.
                if let Some((g, _)) = groups.iter().find(|g| g.0.start == i)
                    && excerpt.events[g.clone()].iter().map(|e| e.dur.len()).sum::<Frac>() > room
                {
                    return None;
                }
                let len = left.min(room);
                let within = self.score.late(place.measure) + place.at;
                let some = if e.is_rest() && e.dur.tuplet.is_none() {
                    decompose(within, len, info.time, None)
                } else if len == e.dur.len() {
                    vec![e.dur]
                } else {
                    Dur::exactly(len, None).map_or_else(|| decompose(within, len, info.time, None), |d| vec![d])
                };
                cuts.push((place, len, some.len()));
                durs.extend(some);
                left = left - len;
                place.at += len;
            }
            let mut pieces = respell(e, durs);
            if let Some(l) = pieces.last_mut() {
                // What is tied on goes on being so.
                l.notes.iter_mut().zip(&e.notes).for_each(|(n, was)| n.tie = was.tie);
            }
            let mut pieces = pieces.into_iter();
            for (at, len, n) in cuts {
                if bars.last().is_none_or(|b| b.at.measure != at.measure) {
                    bars.push(Bar { at, len: Frac::ZERO, events: vec![] });
                }
                let bar = bars.last_mut()?;
                bar.len += len;
                bar.events.extend(pieces.by_ref().take(n));
            }
        }
        for b in &bars {
            self.clear_tuplets(b.at, b.at.at + b.len);
            if !self.splice(b.at, b.len, b.events.clone()) {
                return None;
            }
        }
        // Ties over barlines had nothing to lead to until now.
        for b in &bars[..bars.len().saturating_sub(1)] {
            let tied: Vec<Note> = b.events.last()?.notes.iter().filter(|n| n.tie).cloned().collect();
            self.tie_into(b.at, &tied);
        }
        let start = bars.first().map_or(loc, |b| b.at);
        for (after, d) in &excerpt.marks {
            let (m, at) = self.score.after_barline(self.score.later((start.measure, start.at), *after));
            self.add_direction(start.staff, m, Direction { at, ..d.clone() });
        }
        let last = bars.last().map_or(loc, |b| {
            let before: Frac = b.events[..b.events.len() - 1].iter().map(|e| e.dur.len()).sum();
            Loc { at: b.at.at + before, ..b.at }
        });
        Some((start, last))
    }
}
